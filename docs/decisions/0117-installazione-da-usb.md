# 0117 — Installazione da una chiavetta USB

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** decisioni [0082](0082-supporto-di-installazione.md) e [0111](0111-dischi-usb.md)

## Contesto

Il supporto di installazione funzionava solo come disco interno. Su un computer vero sarà quasi sempre una chiavetta.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Ricerca | **Prima i dischi interni, poi quelli USB** | Se il supporto è già stato trovato, i dischi USB non si toccano |
| Attesa | **20 secondi, poi l'assistente parte senza supporto** | Una chiavetta può comparire tardi, ma l'attesa deve finire |
| Altri dischi USB | **Esclusi dall'installazione** | Di solito contengono i file dell'utente: non si possono cancellare per errore |
| | Proposti come gli altri | Permetterebbe di installare NOVA OS su un disco esterno. Si può aggiungere, con un avviso esplicito |

## Decisione

Come descritto in [Supporto di installazione](../boot/supporto.md).

## Conseguenze

- NOVA OS non si installa ancora su un disco USB.
- Creare una chiavetta vera e usarla su un computer vero richiede un'autorizzazione esplicita.

## Verifica

Scenario `supporto-usb` in QEMU, con una seconda chiavetta che non è un supporto.
