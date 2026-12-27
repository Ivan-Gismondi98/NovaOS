# 0174 — Parti nascoste della scrivania

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** specifica, REV17, cap. 5; decisioni [0102](0102-barra-dock-e-ripartenza.md) e [0131](0131-edit-mode.md)

## Contesto

Edit Mode modificava solo il dock. La REV17 lo prevede anche per launcher, Controlli rapidi e pannelli.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Un solo pannello | Dock, Barra, Launcher e Controlli si scelgono in alto; annullamento e conferma sono comuni | Si prova tutto insieme, e "Fine" salva una volta sola |
| Barra | Si nascondono nome del sistema, data e nome dell'utente | Il resto è la strada verso una funzione |
| Launcher | Si nascondono applicazioni preferite e recenti | Chi mostra lo schermo ad altri può non volerle |
| Controlli rapidi | Si nascondono rete, volume e versione | "Non disturbare" resta: l'icona della barra ne dipende |
| Anteprima | La barra cambia subito. Launcher e controlli si vedono nel pannello, ma lì non si usano | Il pannello occupa il loro posto |
| Come si apre | Anche con il pulsante destro o una lunga pressione sulla barra | Come per il dock |
| Dove si salva | Con le applicazioni preferite, che conosce solo la scrivania | Agli altri programmi non serve saperlo |

## Alternative

- **Nascondere qualsiasi cosa.** Senza l'ora, le notifiche o il menu dell'utente qualcuno non troverebbe più come uscire.
- **Spostare la barra in basso.** Cambia lo spazio di finestre, menu e notifiche: si può aggiungere in seguito.

## Conseguenze

- Il nome dell'utente nascosto resta per chi usa un lettore dello schermo.
- Nascondere le applicazioni recenti non smette di ricordarle: per dimenticarle c'è «Cancella recenti».
- Un aggiornamento pronto compare nei Controlli rapidi anche con la versione nascosta.
- Per la posizione della barra vale la decisione [0208](0208-posizione-della-barra.md), per l'ordine delle voci la [0203](0203-ordine-delle-parti.md).

## Verifica

Su Linux: anteprima, annullamento, uscita senza salvare, conferma, controlli dell'anteprima senza effetto. In QEMU, scenari `disposizione` e `controlli`: ogni passo ha lo schermo atteso, e sul disco restano solo le scelte confermate.
