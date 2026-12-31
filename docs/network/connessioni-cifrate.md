# Connessioni cifrate

`network/nova-tls` cifra una connessione con TLS 1.3 e verifica che il server sia davvero quello richiesto. È una libreria per i programmi con la libreria standard: lavora dentro il programma, quindi il [servizio di rete](servizio-di-rete.md) vede solo dati cifrati. I motivi delle scelte sono nella decisione [0127](../decisions/0127-connessioni-cifrate.md).

```rust
let stream = TcpStream::connect(("example.com", 443))?;
let mut stream = nova_tls::Client::public()?.connect("example.com", stream)?;
stream.write_all(b"...")?;
```

## Regole

- `Client::public` si fida delle autorità riconosciute da Mozilla, `Client::trusting` solo di quelle indicate dal programma.
- **Un certificato non valido non si può accettare.** L'errore è `InvalidData`, e nessun dato del programma è partito.
- Leggere restituisce zero solo se il server ha detto di aver finito. Se la connessione si interrompe prima, l'errore è `UnexpectedEof`: qualcuno potrebbe averla tagliata.
- Ogni connessione usa chiavi nuove. Non si riprendono connessioni precedenti, perché il server riconoscerebbe chi torna.
- Serve l'ora esatta: con un orologio molto sbagliato ogni certificato risulta scaduto o non ancora valido. Può tenerla giusta un [server in rete](../services/orologio.md#ora-dalla-rete).

| Passaggio | Algoritmi accettati |
|---|---|
| Accordo sulla chiave | X25519, P-256 |
| Cifratura | AES-256-GCM, AES-128-GCM, ChaCha20-Poly1305. Quest'ultimo è il primo se il processore non ha istruzioni per AES |
| Certificati | ECDSA P-256 e P-384, Ed25519, RSA da 2048 a 8192 bit, con SHA-256 o più |

## Per il browser

NOVA Browser deve aprire anche i siti meno aggiornati, e seguire molte connessioni insieme senza attenderne una. Usa quindi due aggiunte, che le altre applicazioni non hanno senza chiederle:

- **`Client::for_sites`** accetta anche TLS 1.2, ma solo con chiavi nuove per ogni connessione (ECDHE) e messaggi autenticati (AES-GCM e ChaCha20-Poly1305). Le cifrature più vecchie restano rifiutate.
- **`Client::session`** prepara una `Session`, separata dal canale: i dati passano quando il canale è pronto. `Refusal::of` dice perché un server non è stato accettato: certificato scaduto, di un altro nome, non autentico, o cifrature troppo vecchie.

## Nome del sito nascosto

Di solito una connessione comincia dicendo in chiaro il nome del server. Se il sito pubblica una chiave, `Client::hiding` lo cifra con quella: chi osserva la rete legge solo il nome di chi ospita il sito. È Encrypted Client Hello, RFC 9849; i motivi sono nella decisione [0360](../decisions/0360-nome-del-sito-nascosto.md).

1. `nova_net_client::Network::find_keys` chiede la chiave, solo con i [nomi cifrati](servizio-di-rete.md#nomi-cifrati). Altrimenti risponde che non c'è, senza chiedere nulla.
2. `HiddenName::read` la legge. Se non la sa usare, è come se non ci fosse.
3. `Client::hiding` prepara la connessione, che vale solo con TLS 1.3.
4. Se la chiave era vecchia la connessione non si apre, e `Rejection::of` dice perché: il server ne ha mandata un'altra, oppure non nasconde più i nomi. In entrambi i casi lo ha dimostrato con il certificato del nome visibile.

NOVA Browser fa tutto da solo. Le altre applicazioni devono chiederlo.

## Certificati revocati

Un'autorità può ritirare un certificato prima della scadenza, per esempio perché la chiave è stata rubata. Pubblica un elenco firmato, e nel certificato c'è scritto dove. I motivi delle scelte sono nella decisione [0401](../decisions/0401-certificati-revocati.md).

1. `Session::certificate` restituisce i certificati del server, già verificati.
2. `Certificate::list` dice dove leggere l'elenco. Lo scarica chi ha la rete, in chiaro: la firma basta.
3. `Client::is_revoked` controlla la firma e cerca il certificato. Se l'elenco non serve a saperlo, lo dice.

NOVA Browser lo fa per ogni sito, prima di inviare qualsiasi dato: un solo elenco alla volta per ogni certificato, al massimo 4 MB, e la risposta vale un'ora. `ora-di-rete`, `nomi-cifrati` e `nova-repository-client`, con cui si scaricano applicazioni e aggiornamenti, lo fanno per i propri server, con `Client::ask_list` ed elenchi fino a 512 KB. Un'altra applicazione deve chiederlo.

## Prove

- Su Linux: ogni combinazione di accordo e cifratura; firme create da OpenSSL, corrette e alterate; dati alterati e connessioni tagliate. `cargo nova fuzz certificati firme` cerca certificati e firme alterati che vengano accettati.
- Su Linux, per il browser: TLS 1.2 con ogni cifratura che usa un certificato ECDSA, motivo di ogni rifiuto con entrambe le versioni, e siti veri con certificato RSA in TLS 1.2.
- Su Linux, per i certificati revocati: elenco giusto, alterato, tagliato, che non arriva e di un server che tace.
- In QEMU, scenari `ora-di-rete` e `nomi-cifrati`: un server con il certificato revocato non dà l'ora e non traduce nomi. Scenario `permessi`: un archivio con il certificato revocato non riceve la richiesta.
- In QEMU, scenario `browser-siti`: gli stessi certificati sbagliati, aperti da NOVA Browser, con uno revocato e uno controllato che resta valido.
- Su Linux, per il nome nascosto: chiavi giuste, vecchie, tagliate e di una versione sconosciuta, e i certificati da rifiutare. A mano, con un server scritto con la libreria TLS di Go.
- In QEMU, scenario `browser-nome-nascosto`: NOVA Browser apre tre siti, e la rete simulata cerca i loro nomi in ogni pacchetto. Quello che si può nascondere non c'è.
- In QEMU, scenario `permessi`: un'applicazione scambia 60.000 byte, e rifiuta un certificato scaduto, di un'autorità sconosciuta, di un altro nome, garantito da una chiave troppo corta o da chi non può farlo, con la firma alterata o presentato da chi non ha la chiave.
- A mano, su Linux: `openssl s_server` 3.0 con chiavi RSA, ECDSA ed Ed25519, e con ciascuna cifratura. Senza `Client::for_sites` i server con il solo TLS 1.2 vengono rifiutati.

Il server simulato e i suoi certificati, creati da `generate.sh`, sono in `network/nova-net-simulator`.

## Limiti

- I server con il solo TLS 1.2 si raggiungono solo da NOVA Browser.
- Il nome si nasconde solo ai siti che pubblicano una chiave, e l'indirizzo resta visibile. Con siti veri non è stato provato.
- **I certificati revocati si riconoscono solo se l'autorità pubblica un elenco e se questo arriva.** Li controllano NOVA Browser, gli archivi, l'ora dalla rete e i nomi cifrati. Non si controllano i certificati intermedi.
- L'accordo sulla chiave non resiste ai futuri computer quantistici.
- L'elenco delle autorità fa parte di ogni programma: per aggiornarlo va ricompilato. Un amministratore non può aggiungerne una propria.
- Un programma non può presentarsi con un proprio certificato, né accettare connessioni cifrate.
- Con i certificati veri dei siti è stato provato solo su Linux, non ancora dentro NOVA OS.
- Le librerie RustCrypto e dalek sono molto usate, ma non tutte hanno avuto una revisione esterna.
