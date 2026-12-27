# 0200 — Tastiera italiana o americana

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** REV8; REV17, cap. 3; decisioni [0075](0075-input-delle-finestre.md) e [0157](0157-scorciatoie-scelte-dall-utente.md)

## Contesto

NOVA OS usava sempre la disposizione italiana. Chi ha una tastiera americana trovava simboli diversi da quelli stampati sui tasti, e nel campo della password, che non si vede, non poteva capirne il motivo.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Disposizioni | Italiana e americana | Sono quelle già scritte e provate: le altre si aggiungono allo stesso modo |
| Per chi | Per ogni utente, su tutte le tastiere | È una scelta di chi scrive. Una per tastiera richiede di riconoscerle, e può venire dopo |
| Schermata di accesso | Parte da quella italiana. Un pulsante la mostra e la cambia | Prima di entrare non si sa chi scriverà, e quali scelte ha non va rivelato |
| Schermo bloccato | Parte da quella dell'utente, che la ritrova dopo lo sblocco | Cambiarla per la password non deve modificare le sue scelte |
| Chi può cambiarla | L'utente dalle Impostazioni e la schermata di accesso | A un'altra applicazione il servizio grafico chiude il collegamento |
| Profili salvati | Non la contengono | Dipende dalla tastiera, non dal modo di lavorare |
| Ctrl+Alt+Esc | Non la cambia | Serve a rimediare a un gesto sbagliato, non a una scelta corretta |

## Conseguenze

- Le scorciatoie con una lettera seguono la posizione del tasto. Nelle due disposizioni lettere e cifre sono allo stesso posto.
- Chi usa la tastiera americana preme il pulsante a ogni accesso, se la password contiene simboli. Ricordare l'ultima scelta sul computer è possibile, ma richiede un file che esista prima dell'accesso.
- Altre disposizioni e tasti morti sono arrivati con la decisione [0204](0204-altre-tastiere-e-tasti-morti.md).

## Verifica

Su Linux: cambio tra un tasto e il successivo, rifiuto a chi non è la schermata di accesso, file delle preferenze, profili, schermata e pagina delle Impostazioni. In QEMU:

- `scorciatoie`: `mario` sceglie quella americana e il tasto a destra dello zero scrive `-` invece di `'`;
- `accesso`: a schermo bloccato cambia disposizione, sblocca con la password e ritrova la propria.
