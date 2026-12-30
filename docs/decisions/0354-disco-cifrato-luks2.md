# 0354 — Disco cifrato nel formato LUKS2

- **Stato:** Piano approvato, dettagli da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Responsabile del progetto, 30 dicembre 2026: formato LUKS2, frase all'accensione diversa dalla password di accesso, chiave di recupero su carta, spenta all'inizio, quattro tappe
- **Riferimenti:** [volumi cifrati](../storage/volumi-cifrati.md), [installazione su due versioni](../storage/filesystem.md)

## Contesto

Chi prende il disco di un computer con NOVA OS e lo collega a un altro legge tutti i file. Le password di RustyVault e i segreti delle applicazioni sono già cifrati, i documenti no.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Un formato di NOVA OS | Solo ciò che serve | Nessuno lo ha esaminato, e nessun altro sistema lo apre |
| Cifrare ogni file nel filesystem | Una chiave per utente | Nomi, dimensioni e date restano visibili; andrebbe cambiato il motore ext4 |
| `cryptsetup` nella compatibilità Linux | Già maturo | Programma in C, con privilegi, prima dell'avvio dei servizi |
| **LUKS2, letto e scritto in Rust** | Formato pubblico e studiato; da Linux si recuperano i dati | La nostra realizzazione è nuova e nessun esperto l'ha rivista |

## Decisione

- **Tappe.** Questa è la prima: la libreria `nova-encrypted-volume`. Le altre sono un servizio isolato, l'installazione con l'avvio e infine l'uso con le Impostazioni. Ogni tappa è una PR.
- **Dati:** AES-256-XTS, in settori da 4096 byte. È ciò che `cryptsetup` sceglie da solo.
- **Frasi:** Argon2id. Ogni frase apre una copia della chiave dei dati. Una seconda copia è della chiave di recupero.
- **Che cosa si accetta:** i volumi con AES-256-XTS, SHA-256 e una frase protetta con Argon2 o PBKDF2, con settori da 512 a 4096 byte. Il resto viene rifiutato, non interpretato a metà. Chi apre il volume dice quanta memoria concede: un'intestazione ostile non può chiederne di più.
- **Due intestazioni.** Un'interruzione durante la scrittura ne lascia sempre una intera. Si usa la più recente e l'altra si ripara.
- **Chiavi:** cancellate dalla memoria appena non servono, e mai mostrate nei messaggi.

## Conseguenze

- **È sperimentale finché un esperto non la rivede**, e va detto anche a chi la userà.
- AES viene dalla libreria `aes` di RustCrypto. Il modo XTS, trenta righe, è scritto qui: la libreria `xts-mode`, per sua dichiarazione mai esaminata in modo indipendente, tratta un blocco alla volta, e senza le istruzioni AES del processore è circa nove volte più lenta. Il vettore di IEEE 1619 e il confronto con `cryptsetup` ne provano i risultati, non la resistenza agli attacchi.
- Il formato non autentica i dati: chi modifica il disco non può leggerlo, ma può rovinarne parti o rimettere quelle di prima.
- Protegge un computer spento. Acceso, o sospeso, la chiave è in memoria.
- Chi perde frase e chiave di recupero perde i dati: non c'è un'altra strada.
- La memoria chiesta da Argon2 si stabilisce nella terza tappa, con le misure fatte in NOVA OS.
- Oggi nessun programma di NOVA OS usa la libreria. Toglierla non cambia nulla.

## Verifica

`cargo test --release -p nova-encrypted-volume`. Le prove creano volumi con `cryptsetup` e li aprono con NOVA OS, poi il contrario, compresi i dati e il rifiuto di una frase sbagliata. Danni a una o a entrambe le intestazioni, scritture interrotte, disco di sola lettura e memoria insufficiente sono provati a parte. Il bersaglio `volume-cifrato` di `cargo nova fuzz` legge intestazioni alterate.
