# 0031 — Segreti degli utenti

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 36, 38 e 40; roadmap, Fase 9; decisioni [0029](0029-identita.md) e [0030](0030-permessi.md)

## Contesto

La Fase 9 chiede un luogo sicuro per credenziali e segreti. Il disco non è ancora cifrato, quindi il servizio deve proteggerli da solo.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Origine della chiave | **Password dell'utente** | Funziona su ogni computer e non richiede altro all'utente |
| | Chiave salvata sul disco | Chi legge il disco leggerebbe anche i segreti |
| | TPM | Protegge meglio dai furti; si potrà aggiungere quando ci sarà il driver |
| Chi riceve la password | **Solo il servizio di identità, che consegna una chiave** | Un solo programma conosce le password |
| Calcolo della chiave | **Seconda metà dello stesso risultato di Argon2id** | Un secondo calcolo raddoppierebbe l'attesa a ogni accesso |
| Cambio della password | **Chiave casuale dei segreti, cifrata con quella dell'utente** | Non si riscrive tutto, e un'interruzione non fa perdere nulla |
| Cifratura | **XChaCha20-Poly1305** | Veloce senza istruzioni speciali e sicura con numeri casuali scelti ogni volta |
| | AES-GCM | Senza le istruzioni del processore, che i programmi non possono usare, è lento o espone i tempi |
| Password sostituita da un amministratore | **Segreti illeggibili** | Un amministratore non deve ottenere le credenziali altrui |
| Applicazioni | **Uno spazio ciascuna, senza permesso** | Vedono solo ciò che hanno salvato: una domanda sarebbe inutile |
| File alterato | **L'utente decide se ricominciare** | Il servizio non elimina mai dati da solo |

## Decisione

Come descritto in [Segreti](../services/segreti.md). Formato e protocollo sono provvisori.

Le librerie sono `chacha20poly1305` e le sue dipendenze, del progetto RustCrypto. Nei programmi usano solo istruzioni ordinarie: lo impone `.cargo/config.toml`, perché altrimenti `poly1305` non si compila. Il protocollo sta in una libreria separata, così le applicazioni non contengono la cifratura.

`CommandExt::service`, propria di NOVA OS, permette a un programma ordinario di consegnare un canale a quello che avvia.

## Conseguenze

- Il risultato di Argon2id dipende dalla lunghezza richiesta, quindi le password salvate prima di questa decisione non valgono più. Esistevano solo nelle prove.
- Se il servizio dei segreti viene escluso o abbandonato prima che parta quello di identità, non si può accedere: come per il registro, è una dipendenza dichiarata.
- Dimenticare la password significa perdere i segreti: l'interfaccia dovrà dirlo, e servirà un modo per conservarne una copia.
- Un generatore di numeri casuali del sistema sostituirà quello del solo processore.

## Verifica

Prove di `services/nova-secrets`, `services/nova-secrets-protocol` e `services/nova-accounts`; `cargo nova run --scenario permessi` e `--scenario identita`.
