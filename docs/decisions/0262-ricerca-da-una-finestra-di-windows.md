# 0262 — Una scorciatoia per la ricerca anche dentro Windows

- **Stato:** Da approvare con la sua pull request
- **Data:** 29 dicembre 2026
- **Riferimenti:** [ricerca sopra a ogni finestra](0260-ricerca-sopra-alle-finestre.md), [scorciatoie](../design/NOVA_INTERACTION_SETTINGS.md#scorciatoie)

## Contesto

Su un computer Windows, con NOVA OS in una finestra di QEMU, Sistema+Spazio non apre la ricerca. Windows usa Windows+Spazio per cambiare la lingua della tastiera ([elenco di Microsoft](https://support.microsoft.com/en-us/help/12445/windows-keyboard-shortcuts)), quindi la combinazione non arriva alla finestra. Su Linux la stessa finestra di QEMU la riceve.

## Decisione

La ricerca si apre anche con **Ctrl+Alt+R**. Sistema+Spazio e Sistema+F restano, e i menu continuano a mostrare la prima.

| Combinazione | Perché no |
|---|---|
| Ctrl+Spazio | Con Ctrl da solo un'applicazione perderebbe le proprie |
| Alt+Spazio | In Windows apre il menu della finestra |
| Ctrl+Alt+Spazio | La usano altri programmi per Windows, tra cui l'app di Claude |
| Ctrl+Alt+F | Nella finestra di QEMU passa a schermo intero |

## Conseguenze

- Un'applicazione di NOVA OS non può usare Ctrl+Alt+R. Chi l'aveva già data ad altro conserva la propria scelta.
- Le altre scorciatoie con il tasto Sistema, compresa quella del launcher, possono restare a Windows. Nella pagina Tastiera si può scegliere Ctrl+Alt con una lettera.

## Verifica

Su Linux, prove delle preferenze e della finestra `gtk` di QEMU, che consegna Ctrl+Alt+R alla macchina virtuale. In QEMU lo scenario `ricerca` apre la ricerca così. Dentro Windows non è ancora provata.
