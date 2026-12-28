# 0230 — RustyVault: archivio cifrato e finestra

- **Stato:** Presa durante la delega della notte del 27 dicembre, da rivedere. La cifratura attende un esperto
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor ha approvato l'unione il 28 dicembre 2026, con l'avviso sulla cifratura. I dettagli sono da rivedere
- **Riferimenti:** specifica, cap. 23; REV15; roadmap, Fase 16; decisioni [0031](0031-segreti.md), [0077](0077-copie-di-sicurezza.md) e [0086](0086-regole-delle-password.md)

## Contesto

La specifica chiede un gestore locale con password principale, chiave di recupero, blocco dopo cinque minuti e nessuna rete. Le regole sulle password esistevano già; mancavano la cifratura e il programma. La specifica vieta di inventare protocolli e chiede che la progettazione sia controllata da un esperto.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Librerie | `argon2` e `chacha20poly1305`, già nel sistema | Nessuna dipendenza nuova, stesse prove con i valori di riferimento |
| Password principale | Argon2id con 64 MiB e 3 passaggi, almeno 12 caratteri | È la seconda scelta della RFC 9106, con un solo thread. Il file può finire su un disco esterno, dove i tentativi non si limitano: serve più che per l'accesso |
| Chiavi | Una casuale per il contenuto, cifrata con la password e con la chiave di recupero | Come nelle copie di sicurezza. Ognuna delle due basta da sola |
| Cambio della password | Cambiano insieme password, chiave di recupero e chiave del contenuto | Chi conosce la password vecchia e ha un file vecchio ne ricava la chiave del contenuto. Se restasse la stessa, leggerebbe anche il file nuovo |
| Chiave di recupero | Si vede una volta; le chiavi nuove valgono solo dopo «L'ho scritta» | Un'interruzione non lascia un archivio che nessuno può riaprire |
| Dove sta il file | Nella cartella dell'applicazione, diversa per ogni utente | Le altre applicazioni non la vedono, e non compare tra i documenti |
| Password diversa da quella di accesso | Sì | Chi trova il computer acceso, o un amministratore che cambia la password di accesso, non apre l'archivio |
| Permessi | Nessuno, nemmeno la rete | Il programma non può inviare nulla |
| Copie | Il file cifrato, com'è, dove vuole l'utente. Diventa l'archivio solo dopo essersi aperto, e mai al posto di uno che funziona | Una copia sbagliata o vecchia non cancella password |
| Copie automatiche | Un ripristino intero riporta anche l'archivio, accanto ai documenti | Le copie lo contenevano già, ma nessuno poteva riprenderlo |
| Finestre | Una sola | Due sovrascriverebbero lo stesso file |
| Password copiata | Sparisce dagli appunti dopo un minuto, a meno che nel frattempo si copi altro | Il tempo lo conta il servizio grafico: vale anche se RustyVault è chiuso |
| Dimensioni del file | Arrotondate a 4 KiB | Non dicono quanto è lunga una password |

La specifica cita anche una protezione con il TPM e la biometria: richiedono driver che non esistono ancora.

## Alternative

- **Usare il servizio dei segreti.** Si apre con la password di accesso, che è già scritta quando qualcuno trova il computer acceso, e ha limiti pensati per poche credenziali.
- **SQLite.** Transazioni e ricerca non servono per qualche centinaio di voci lette tutte insieme, ed è una libreria in C.
- **Una stima della robustezza con `zxcvbn`.** Vedi la [0086](0086-regole-delle-password.md).

## Conseguenze

- Finché un esperto non controlla la cifratura, la finestra lo dice e consiglia di non affidarle l'unica copia di una password importante.
- Chi perde sia la password sia la chiave di recupero perde l'archivio.
- Chi può scrivere sul disco può rimettere un archivio vecchio: dal file non si capisce.
- I campi di testo della finestra restano in memoria finché il sistema non la riusa: il programma azzera solo l'archivio aperto.
- Il protocollo grafico ha una richiesta in più, `CopyBriefly`.

## Resta da fare

Importazione da altri programmi, proposta delle password in NOVA Browser, blocco insieme allo schermo.

## Verifica

Vedi [RustyVault](../apps/rustyvault.md#prove).
