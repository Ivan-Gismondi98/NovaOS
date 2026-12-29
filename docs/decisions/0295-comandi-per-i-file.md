# 0295 — Comandi per i file nella shell

- **Stato:** Da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Scelta con la delega notturna del responsabile, 29 dicembre 2026: copre anche il via libera che la [0251](0251-shell.md) chiedeva per la terza e la quarta tappa
- **Riferimenti:** decisioni [0251](0251-shell.md) e [0284](0284-shell-dal-vivo.md)

## Contesto

La shell da sola non sa elencare, copiare o eliminare un file. La 0251 elencava i comandi necessari e proponeva quelli di uutils, provati fuori dal repository.

## Alternative

| Alternativa | Per | Contro |
|---|---|---|
| **Comandi propri, `terminal/nova-commands`** | Nessuna dipendenza; messaggi in italiano; copie e spostamenti con le garanzie di RustyFiles | Solo le opzioni più usate; da mantenere |
| uutils 0.13.0, licenza MIT | Quasi tutte le opzioni di GNU | Nove comandi su tredici richiedono modifiche da mantenere a ogni versione; decine di librerie; messaggi in inglese |
| Metà e metà | Meno codice proprio | Due stili di messaggi e di opzioni nella stessa shell |

## Decisione

Quattordici comandi propri: `cat`, `cp`, `date`, `head`, `ls`, `mkdir`, `mv`, `rm`, `rmdir`, `sleep`, `sort`, `tail`, `touch`, `wc`.

- Hanno le opzioni più usate di GNU, con lo stesso significato. **Un'opzione che manca è un errore**, mai ignorata.
- `cp` e `mv` scrivono con un nome provvisorio, `.rustyfiles-incompleto-N`, e danno al file il suo nome solo quando è completo e sul disco. Un'interruzione non lascia un documento a metà al posto di quello vecchio. RustyFiles riconosce già quel nome.
- `mv` tra dischi diversi confronta la copia prima di eliminare l'originale.
- `rm` rifiuta sempre `/`, le sue cartelle come `/documenti`, `.` e `..`, anche con `-f`. Senza `-i` o `-I` non chiede altro, come in bash.

## Conseguenze

- Uno script che usa un'opzione rara si ferma con un messaggio chiaro, e va adattato.
- `rm` elimina per sempre: non usa il Cestino. La domanda lo ricorda.
- I comandi sono piccoli e separati: si possono sostituire uno alla volta con quelli di uutils, se servissero più opzioni.
- I limiti sono in [Shell](../apps/shell.md#comandi).

## Verifica

- Su Linux, dove GNU ha lo stesso comando, uscita, file e codice devono coincidere.
- Scenario QEMU `shell-dal-vivo`: crea, copia, sposta ed elimina file e cartelle, poi li controlla sul disco da Linux. Chi non ha concesso le modifiche riceve un rifiuto.
