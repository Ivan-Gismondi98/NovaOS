# 0360 — Nome del sito nascosto

- **Stato:** Da rivedere: scelta fatta per delega notturna del 30 dicembre 2026
- **Data:** 30 dicembre 2026
- **Approvata da:** In attesa del responsabile del progetto
- **Riferimenti:** decisioni [0127](0127-connessioni-cifrate.md) e [0283](0283-nomi-cifrati.md); [connessioni cifrate](../network/connessioni-cifrate.md); RFC 9849, RFC 9180, RFC 9460

## Contesto

Anche con i [nomi cifrati](0283-nomi-cifrati.md), una connessione TLS comincia dicendo in chiaro il nome del sito, perché lo stesso server può ospitarne molti. Chi gestisce la rete lo legge. Con Encrypted Client Hello il sito pubblica una chiave insieme ai propri indirizzi, e il browser la usa per cifrare quel nome: in chiaro resta solo quello di chi ospita il sito.

## Alternative

| Scelta | A favore | Contro |
|---|---|---|
| **Encrypted Client Hello, RFC 9849, con `rustls`** | È lo standard, il protocollo è già nella libreria usata, i grandi fornitori lo offrono | Vale solo per i siti che pubblicano le chiavi. Richiede TLS 1.3 |
| Passare tutto da una VPN | Nasconde anche gli indirizzi | Il nome lo legge chi gestisce la VPN. Si può già fare |
| Passare da un intermediario, come Tor | Nasconde anche chi si collega | Un altro ordine di complessità e di lentezza |

Per la cifratura (HPKE, RFC 9180) `rustls` offre solo quella di `aws-lc-rs`, che contiene C e assembly. Si usa la libreria `hpke`, in Rust, sopra gli stessi componenti già presenti.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Quando si usa | Sempre, se i nomi sono cifrati e il sito pubblica una chiave. Nessuna opzione nuova | Con i nomi in chiaro la domanda stessa direbbe quale sito si cerca: nascondere il resto non servirebbe |
| Chi lo usa | NOVA Browser, sulla porta 443 | È il programma che apre siti a scelta dell'utente. Gli altri possono farlo con le stesse librerie |
| Se la domanda sulle chiavi non riceve risposta | Il sito non si apre | Altrimenti basterebbe bloccare quella domanda per far uscire il nome. Lo chiede anche la RFC 9460, cap. 3.1 |
| Se il sito ha cambiato chiavi | Il server lo dimostra con il certificato del nome visibile, e ne manda di nuove: si riprova una volta sola | È ciò che prevede la RFC 9849, cap. 6.1.6 |
| Se il server dimostra di non nascondere più i nomi | Si riprova una volta, con il nome visibile | Lo prevede la stessa RFC: senza, un errore del sito lo renderebbe irraggiungibile. Chi osserva la rete non può provocarlo, perché non ha quel certificato |
| Chiavi che non si sanno usare, o oltre 253 byte | Come se non ci fossero | Una chiave comune ne occupa circa 70, e così la risposta resta in un solo messaggio |
| Per quanto si ricordano | 5 minuti, e 1 minuto se il sito non ne ha. Solo in memoria | Una domanda per sito, non per connessione |
| Fingere di nascondere il nome anche quando non si può (GREASE) | No | Obbligherebbe a TLS 1.3 anche con i siti che non lo hanno |

## Conseguenze

- La prima connessione a un sito attende una risposta in più dal server dei nomi, ma solo con i nomi cifrati accesi.
- **Resta visibile l'indirizzo del sito**: se ne ospita uno solo, dice comunque quale. Il nome è nascosto davvero solo dove un fornitore ospita molti siti.
- Chi osserva capisce che un nome è stato nascosto, e una rete può bloccare queste connessioni. Il sito allora non si apre: il nome non esce.
- Se il sito non pubblica una chiave il nome resta leggibile, e il browser non lo segnala.
- Reversibile: senza nomi cifrati nulla cambia.

## Verifica

- Su Linux: `cargo test -p nova-tls --test hidden`, con chiavi giuste, vecchie e alterate e con i certificati da rifiutare; `cargo test -p nova-browser-network`, con un sito che ha smesso e con la domanda rimasta senza risposta.
- In QEMU, `cargo nova run --scenario browser-nome-nascosto`: NOVA Browser apre tre siti. La rete simulata cerca i loro nomi in ogni pacchetto: trova quelli dei due che non lo nascondono, non quello del terzo.
- A mano, su Linux, con un server scritto con la libreria TLS di Go, che è un'altra realizzazione dello stesso standard: nome nascosto riconosciuto, anche quando il server chiede di ripetere l'inizio, e chiavi vecchie sostituite da quelle che manda.
- **Non provato** con siti veri. Il motore dello scenario è quello finto: chiede le connessioni come quello vero, ma non disegna le pagine.
