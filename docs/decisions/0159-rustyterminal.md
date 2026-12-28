# 0159 — RustyTerminal, finestra dei programmi da riga di comando

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** decisioni [0161](0161-terminale.md), [0163](0163-schermo-del-terminale.md) e REV15, che ne stabilisce il nome

## Contesto

I programmi per Linux da riga di comando funzionano, ma nessuno poteva usarli senza una prova automatica. Mancava la finestra che ne mostra il testo e porta loro i tasti.

NOVA OS non ha ancora una propria shell: quale adottare è una decisione aperta, ora nella [0251](0251-shell.md).

## Decisione

- RustyTerminal è **la finestra di un'applicazione**, non un'applicazione a sé. Un pacchetto per Linux con `terminale = sì` nel manifesto si apre lì.
- Il gestore delle applicazioni lo avvia **al posto** dell'applicazione, con le sole cartelle e i soli permessi che le spettano. RustyTerminal avvia poi il programma e tiene per sé lo schermo.
- I **caratteri** si disegnano in una griglia, un componente nuovo di `nova-ui-core`. Finché ha la tastiera riceve ogni tasto, compresi Tab ed Esc.
- La libreria standard permette di consegnare a un programma gli handle con cui chi lo avvia e il livello di compatibilità si avvisano: `CommandExt::signals`.

| Tema | Scelta | Motivo |
|---|---|---|
| Carattere | Noto Sans Mono, licenza OFL 1.1, contenuto solo in RustyTerminal | Stessa famiglia dell'interfaccia. Gli altri programmi non crescono |
| 16 colori | Diversi per temi chiari e scuri | Quelli tradizionali non si leggono su un fondo chiaro |
| Copiare e incollare | Ctrl+Maiusc+C e Ctrl+Maiusc+V | Ctrl+C serve a interrompere un programma |
| Testo incollato con più righe | Una domanda, se il programma non sa distinguerlo da quello scritto | Ogni riga verrebbe eseguita subito |
| Appunti senza il permesso | Permessi al solo RustyTerminal | Incolla l'utente. Il programma non può chiedere gli appunti né leggerli |
| Titolo | Prima il nome dell'applicazione, poi quello scelto dal programma | Un programma non può farsi passare per un'altra applicazione |
| Fine del programma | La finestra si chiude, ma dopo un errore resta | Il messaggio si deve poter leggere |
| Chiusura | Domanda se la shell sta eseguendo qualcosa; poi un secondo per finire | Il lavoro in corso non si perde per sbaglio, e nulla resta attivo di nascosto |

## Alternative scartate

- **Un terminale unico per tutte le applicazioni.** Avrebbe i permessi di tutte.
- **Consegnare all'applicazione il canale dello schermo.** Un programma per Linux non sa usarlo, e potrebbe aprire finestre a proprio nome.
- **Alacritty o WezTerm.** Richiedono OpenGL e librerie in C.
- **Una shell provvisoria.** Diventerebbe un'abitudine difficile da cambiare prima di una scelta.

## Verifica

Scenario `terminale` in QEMU: la `bash` di Ubuntu in due temi, con colori, selezione, copia e incolla, Ctrl+C, ridimensionamento, domanda alla chiusura, uscita e uscita con un errore. Ogni schermata coincide con quella attesa. Su Linux, prove con un programma finto per tasti, cronologia, puntatore e testo su più righe.
