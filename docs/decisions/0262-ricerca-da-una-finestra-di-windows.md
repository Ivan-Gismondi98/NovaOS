# 0262 — Scorciatoie della ricerca, anche dentro Windows

- **Stato:** Approvata
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha approvato Ctrl+Alt+R, poi ha chiesto Sistema+F. Tenere anche le altre due è una proposta di chi l'ha realizzata
- **Riferimenti:** [ricerca sopra a ogni finestra](0260-ricerca-sopra-alle-finestre.md), [scorciatoie](../design/NOVA_INTERACTION_SETTINGS.md#scorciatoie)

## Contesto

Su un computer Windows, con NOVA OS in una finestra di QEMU, Sistema+Spazio non apre la ricerca. Windows usa Windows+Spazio per cambiare la lingua della tastiera ([elenco di Microsoft](https://support.microsoft.com/en-us/help/12445/windows-keyboard-shortcuts)), quindi la combinazione non arriva alla finestra. Su Linux la stessa finestra di QEMU la riceve.

## Decisione

| Combinazione | Uso |
|---|---|
| **Sistema+F** | La principale, quella che la pagina Tastiera mostra |
| Sistema+Spazio | Resta, per chi viene da macOS |
| **Ctrl+Alt+R** | Per NOVA OS in una finestra di Windows. Lì Windows+F apre l'Hub di Feedback e non arriva |

Per la terza sono state scartate:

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

Su Linux, prove delle preferenze e della finestra `gtk` di QEMU, che consegna Ctrl+Alt+R alla macchina virtuale. In QEMU lo scenario `ricerca` le usa tutte e tre. Dentro Windows non è ancora provata.
