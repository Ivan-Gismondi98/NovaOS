# 0079 — Installazione su un disco

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 39; roadmap, Fase 15; decisioni [0065](0065-versioni-del-sistema.md), [0066](0066-installazione-delle-versioni.md) e [0078](0078-piano-di-installazione.md)

## Contesto

Il piano di installazione decide le partizioni. Serve chi le riempie e rende il disco avviabile.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Fonte del sistema | **La stessa immagine firmata degli aggiornamenti** | Un solo formato, controllato a ogni blocco e riletto dal disco |
| | Copia del sistema in esecuzione | Copierebbe anche eventuali alterazioni |
| Installazione interrotta | **Lo stato delle versioni si scrive per ultimo** | Finché manca, il disco non si avvia come NOVA OS |
| | Una partizione di segnalazione | Un'altra struttura da mantenere coerente |
| Dati iniziali | **Solo cartelle vuote** | Tutto ciò che appartiene alla versione sta nel volume di sistema. Anche gli sfondi, che prima stavano tra i dati |
| Seconda versione | **Posto lasciato vuoto** | Lo riempie il primo aggiornamento |

## Decisione

Come descritto in [Installazione](../boot/installazione.md#dal-piano-al-sistema).

## Conseguenze

- Il programma di scelta della versione non è coperto dalla firma dell'immagine: chi prepara il supporto di installazione deve garantirlo. La verifica arriverà con Secure Boot.
- **La libreria non sceglie dischi e non chiede conferme**: spetta al programma che la userà.

## Verifica

Prove di `boot/nova-installer`, con un'interruzione a ogni scrittura; `cargo nova run --scenario installazione`.
