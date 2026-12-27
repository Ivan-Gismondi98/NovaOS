# 0130 — Gesti scelti dall'utente

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** specifica, REV17, cap. 3, 8 e 9; REV19, cap. 3; decisioni [0101](0101-preferenze-dell-utente.md), [0104](0104-rustysettings-e-applicazioni-del-sistema.md) e [0109](0109-gesti-in-un-servizio.md)

## Contesto

La REV17 vuole clic e gesti configurabili da ogni utente, con profili pronti, modifiche singole e un ripristino sempre raggiungibile. Finora il sistema usava soltanto il profilo Standard.

## Decisione

Le Impostazioni hanno la pagina "Interazione e gesti". Le scelte appartengono all'utente e restano nel servizio delle preferenze.

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa si salva | Il profilo di partenza, scorrimento e tempi, e i soli gesti che l'utente ha cambiato | Se un profilo migliora, chi lo usa riceve il miglioramento |
| Dove | `preferenze/<numero>-gesti.txt`, scritto come le altre preferenze | Uno spegnimento improvviso lascia una scelta intera |
| Cambio di profilo | Toglie le modifiche fatte a mano, e la pagina lo dice prima | Un miscuglio tra due profili sarebbe difficile da capire |
| Operazioni che si possono assegnare | Un elenco chiuso di dodici, nessuna distruttiva | REV17, cap. 9: niente azioni irreversibili con un gesto facile |
| Operazioni non ancora presenti | Restano nell'elenco con "non ancora disponibile" | I profili le prevedono; nasconderle farebbe sembrare vuoto il gesto |
| Quando valgono | Subito, senza riavviare nulla | Un gesto si prova mentre si sceglie |
| Ripristino | Ctrl+Alt+Esc riporta al profilo Standard fino alla fine della sessione | Funziona anche se le Impostazioni non si riescono a usare, e non cancella le scelte |
| Chi le conosce | Servizio grafico e servizio dei gesti, dal programma iniziale | Un'applicazione non sa come l'utente usa le mani |

## Alternative scartate

- **Salvare l'intero profilo.** Più grande, e fermo alla versione del giorno in cui è stato scelto.
- **Lasciare assegnare qualunque operazione.** Spegnere il computer con tre dita sarebbe permesso.
- **Ctrl+Alt+Esc che cancella le scelte.** Chi lo preme per errore perderebbe il proprio lavoro.

## Conseguenze

- Dopo Ctrl+Alt+Esc le Impostazioni mostrano ancora le scelte salvate. Tornano a valere dalla sessione successiva o alla prossima modifica.
- Clic e pressione prolungata non si possono ancora riassegnare: finché mancano applicazioni che li usano, la scelta non avrebbe effetto.
- Profili con un nome proprio, esportazione e importazione restano da fare. Il formato esiste già in `nova-interaction`.
