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
- Serve l'ora esatta: con un orologio molto sbagliato ogni certificato risulta scaduto o non ancora valido.

| Passaggio | Algoritmi accettati |
|---|---|
| Accordo sulla chiave | X25519, P-256 |
| Cifratura | AES-256-GCM, AES-128-GCM, ChaCha20-Poly1305. Quest'ultimo è il primo se il processore non ha istruzioni per AES |
| Certificati | ECDSA P-256 e P-384, Ed25519, RSA da 2048 a 8192 bit, con SHA-256 o più |

## Prove

- Su Linux: ogni combinazione di accordo e cifratura; firme create da OpenSSL, corrette e alterate; dati alterati e connessioni tagliate. `cargo nova fuzz certificati firme` cerca certificati e firme alterati che vengano accettati.
- In QEMU, scenario `permessi`: un'applicazione scambia 60.000 byte, e rifiuta un certificato scaduto, di un'autorità sconosciuta, di un altro nome, garantito da una chiave troppo corta o da chi non può farlo, con la firma alterata o presentato da chi non ha la chiave.
- A mano, su Linux: `openssl s_server` 3.0 con chiavi RSA, ECDSA ed Ed25519, e con ciascuna cifratura. I server con il solo TLS 1.2 vengono rifiutati.

Il server simulato e i suoi certificati, creati da `generate.sh`, sono in `network/nova-net-simulator`.

## Limiti

- I server con il solo TLS 1.2 non si raggiungono.
- **Non si controlla se un certificato è stato revocato.**
- L'accordo sulla chiave non resiste ai futuri computer quantistici.
- L'elenco delle autorità fa parte di ogni programma: per aggiornarlo va ricompilato. Un amministratore non può aggiungerne una propria.
- Un programma non può presentarsi con un proprio certificato, né accettare connessioni cifrate.
- Mai provato con siti veri: l'ambiente di sviluppo usato non li raggiunge.
- Le librerie RustCrypto e dalek sono molto usate, ma non tutte hanno avuto una revisione esterna.
