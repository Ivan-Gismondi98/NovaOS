# 0131 — Edit Mode della scrivania

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** specifica, REV17, cap. 5; REV19, cap. 3.3; decisioni [0101](0101-preferenze-dell-utente.md), [0102](0102-barra-dock-e-ripartenza.md) e [0130](0130-gesti-scelti-dall-utente.md)

## Contesto

La REV17 chiede di modificare i componenti della scrivania direttamente sullo schermo, con anteprima, annullamento e conferma. Il primo è il dock, l'unico che oggi si può spostare.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa si modifica | Posizione, dimensione dall'80% al 140%, ordine delle applicazioni preferite | Sono le proprietà che il dock possiede; forma, colore e opacità seguono il tema e restano leggibili |
| Come si apre | Pulsante destro o pressione di tre secondi sul dock, Sistema+E, menu dell'utente | Ogni persona trova una strada adatta: mouse, tocco, tastiera, menu |
| Durata della pressione | Quella del profilo di gesti dell'utente; con Minimal non si apre | REV19: si può cambiare o disattivare |
| Anteprima | Il vero dock cambia subito, e anche lo spazio delle finestre | Si vede il risultato, non un disegno |
| Conferma | Solo "Fine" salva. Esc e la chiusura tornano alla disposizione di prima | Una prova non lascia tracce |
| Annullamento | Un passo alla volta; un intero movimento del cursore è un passo | Annullare dieci passi del cursore sarebbe faticoso |
| Pannello | Resta aperto se si preme altrove, e intanto il dock non avvia applicazioni | Una pressione fuori posto non fa perdere le modifiche |
| Se la scrivania si interrompe | Torna la disposizione salvata | Non serve altro stato da conservare |
| Dove si salva | Nelle preferenze: `dock`, `dimensione-dock`, e nell'elenco delle applicazioni preferite | Le stesse che cambiano le Impostazioni |

## Alternative scartate

- **Trascinare soltanto.** Esclude chi usa la tastiera o non riesce a tenere premuto. Il trascinamento potrà aggiungersi ai pulsanti.
- **Chiedere conferma all'uscita.** Una domanda in più ogni volta, mentre "Fine" è già una conferma.
- **Salvare a ogni modifica.** Un errore resterebbe, e un arresto a metà lascerebbe una disposizione non voluta.

## Conseguenze

- Dock, icone, margini delle finestre e nomi accanto alle icone dipendono dalla dimensione scelta.
- Launcher, Controlli rapidi e barra non si potevano ancora modificare: si è aggiunto con la decisione [0174](0174-parti-nascoste-della-scrivania.md).
- La dimensione arriva a tutte le applicazioni insieme all'aspetto, perché usa lo stesso messaggio. Non contiene informazioni riservate.
