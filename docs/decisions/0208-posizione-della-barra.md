# 0208 — Posizione della barra

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** specifica REV19, cap. 3; decisioni [0131](0131-edit-mode.md), [0174](0174-parti-nascoste-della-scrivania.md) e [0203](0203-ordine-delle-parti.md)

## Contesto

Edit Mode deve permettere di scegliere dove sta la barra. Finora era sempre in alto, e finestre, menu, dock e notifiche lo davano per scontato.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Posizioni | In alto, come all'inizio, o in basso | Di lato servirebbe un'altra forma per orologio, nome dell'utente e menu |
| Dock in basso | Sta sopra la barra | Restano due parti distinte, e il dock non cambia aspetto |
| Menu | Si aprono verso l'alto e crescono dal basso | Restano vicini al pulsante che li apre |
| Edit Mode | Il suo pannello resta in alto | Mentre si prova una posizione, il pulsante appena premuto non deve spostarsi |
| Dove si conserva | Con preferite, parti nascoste e ordine | È una scelta di ogni utente, e la conosce solo la sua scrivania |

## Alternative scartate

- **Unire dock e barra quando stanno dallo stesso lato.** Sarebbe un componente nuovo, con regole proprie per lo spazio. Si può proporre in seguito.
- **Nascondere il dock.** Toglierebbe all'utente una parte che non ha chiesto di togliere.

## Conseguenze

- Il protocollo tra scrivania e servizio grafico ha un posto in più, per i menu che crescono verso l'alto.
- Con la barra e il dock in basso, le finestre hanno lo stesso spazio di prima.
- La schermata di accesso non cambia: compare prima di conoscere le scelte dell'utente.

## Verifica

Su Linux: posto di barra, dock e menu, spazio delle finestre, annullamento e ripristino. In QEMU, scenario `disposizione`: `mario` sposta la barra in basso, la salva, apre il launcher e il menu dell'utente, ed esce. Lo schermo coincide ogni volta con quello atteso.
