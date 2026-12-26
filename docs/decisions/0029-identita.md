# 0029 — Utenti, accesso e sessioni

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 6.3-6.5, 37, 38 e 40; roadmap, Fase 9; decisioni [0010](0010-handle-e-messaggi.md), [0025](0025-programma-iniziale.md) e [0028](0028-registro-delle-operazioni.md)

## Contesto

La specifica chiede account locali, amministratori separati dagli utenti standard, sessioni isolate e un ospite temporaneo, senza obbligo di account in rete.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Identità di chi chiede | **Un canale per ruolo** | Segue il modello a capability: nulla da dichiarare, nulla da falsificare |
| | Numero dell'utente nel processo, verificato dal kernel | Più vicino ad altri sistemi, ma dà un diritto implicito a ogni programma |
| Amministrazione | **Canale separato, dopo la password, per 5 minuti** | I programmi di un amministratore restano normali |
| | Tutta la sessione con diritti elevati | Più comodo, ma un programma ostile avrebbe tutto |
| Passaggio dall'accesso alla sessione | **Biglietto casuale, valido una volta** | Il programma di accesso non sceglie l'utente |
| | Il programma di accesso indica l'utente | Più semplice, ma un suo difetto aprirebbe ogni sessione |
| Password | **Argon2id, 19 MiB e 2 passaggi** | Raccomandato da OWASP e dall'RFC 9106; frena chi prova molte password con una scheda grafica |
| | scrypt, PBKDF2 | Validi, meno resistenti a parità di tempo |
| Implementazione | **Crate `argon2` di RustCrypto** | Rust, licenza permissiva, molto usata. Non si scrive crittografia propria |
| Tentativi errati | **Attesa crescente per nome** | Frena gli attacchi senza bloccare un utente per sempre |
| | Blocco definitivo | Chiunque potrebbe escludere un utente |
| Elenco degli utenti | **Testo rigido; un errore ferma il servizio** | Leggibile per il recupero, mai interpretato in modo permissivo |
| Senza programma di accesso | **Sessione dell'ospite** | Nessun utente nasce con una password predefinita |
| Numeri casuali | **Istruzione `RDRAND` del processore, altrimenti rifiuto** | Meglio non creare una password che crearla debole |

## Decisione

Come descritto in [Identità](../services/identita.md). Protocollo, formato e costi sono provvisori.

`argon2` è una copia modificata: l'originale compila sempre una parte in AVX2, che il compilatore non accetta per programmi senza registri vettoriali. La modifica è in [`third_party`](../../third_party/README.md).

## Conseguenze

- Il motore dei permessi potrà basare i profili sui ruoli.
- La schermata di accesso dovrà solo inviare nome e password e consegnare un biglietto.
- La protezione da chi ha il disco in mano richiede la cifratura, prevista in una fase successiva.
- Fidarsi soltanto del processore per i numeri casuali è provvisorio: servirà un generatore di sistema che unisca più fonti.

## Verifica

Prove di `services/nova-accounts` e `services/nova-identity-protocol`; `cargo nova run --scenario identita` e `--scenario sistema`.
