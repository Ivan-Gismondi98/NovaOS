# 0127 — Connessioni cifrate

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** decisioni [0035](0035-collocazione-della-rete.md) e [0064](0064-archivi-di-pacchetti.md); specifica REV19, rete e DNS cifrato

## Contesto

Nomi DNS cifrati, archivi di applicazioni, aggiornamenti e browser hanno bisogno di TLS. I programmi di NOVA OS si scrivono in Rust e il progetto non scrive crittografia propria.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Protocollo | **`rustls`** | In Rust, molto usato e provato, con revisioni esterne |
| | Una libreria in C, come OpenSSL | Contraria alla regola del solo Rust |
| Calcoli | **RustCrypto e dalek, collegati da `nova-tls`** | Tutti in Rust. In parte già usati dal sistema |
| | `ring` o `aws-lc-rs`, quelli abituali di `rustls` | Contengono C e assembly |
| | `graviola` | Assembly verificato e veloce, ma richiede AVX2, che i programmi non possono ancora usare |
| | `rustls-rustcrypto` | Fa lo stesso collegamento, ma è ancora una versione preliminare |
| Versioni | **Solo TLS 1.3** | Più semplice e senza le scelte deboli delle precedenti |
| | Anche 1.2 | Serve per i siti meno aggiornati: si valuterà con NOVA Browser |
| Dove | **Dentro il programma** | Il servizio di rete non vede i dati, e un difetto riguarda un solo programma |
| | Nel servizio di rete | Un difetto esporrebbe le connessioni di tutti |
| Autorità | **Elenco di Mozilla incluso nel programma** | Funziona subito, e nessun programma può modificare quello degli altri |
| | Un elenco del sistema | Si aggiorna da solo e ammette autorità aziendali: è il passo successivo |

## Decisione

Come descritto in [Connessioni cifrate](../network/connessioni-cifrate.md).

## Conseguenze

- `nova-tls` contiene solo il collegamento tra le librerie, circa 500 righe: è comunque codice delicato, da includere nella revisione di sicurezza esterna.
- I calcoli sono più lenti di quelli in assembly. Se il browser ne risentisse si valuterà `graviola`, dopo aver permesso AVX2 ai programmi.
- La revoca dei certificati e l'accordo resistente ai computer quantistici restano da aggiungere.

## Verifica

Prove su Linux, con OpenSSL e in QEMU, scenario `permessi`: vedere [Prove](../network/connessioni-cifrate.md#prove).
