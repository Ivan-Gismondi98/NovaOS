# 0126 — Dischi con settori da 4096 byte

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** decisioni [0015](0015-dispositivi-a-blocchi.md), [0088](0088-dischi-nvme.md) e [0111](0111-dischi-usb.md)

## Contesto

Alcuni dischi recenti, soprattutto grandi dischi esterni e unità NVMe, usano solo settori da 4096 byte. Finora venivano rifiutati.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Unità del protocollo | **Resta di 512 byte; il disco dichiara quanti ne trasferisce insieme** | Filesystem e servizi non cambiano |
| | L'unità del disco | Ogni programma dovrebbe gestire due unità, con il rischio di confonderle |
| Richieste più piccole di un settore | **Le completa la libreria del client, che legge il resto e lo riscrive** | Il driver resta semplice e non modifica mai dati che nessuno gli ha chiesto |
| | Le completa il driver | Un errore riguarderebbe tutti i client |
| | Rifiutarle | Alcune strutture dei filesystem sono più piccole |
| Installazione su questi dischi | **Rifiutata per ora** | La partizione di avvio va creata in un altro modo, da provare con il firmware |

## Decisione

Come descritto in [Dischi](../drivers/dischi.md#settori-da-4096-byte).

## Conseguenze

- Una scrittura più piccola di un settore ne richiede due. Se si interrompe può rovinare i dati vicini, come accade nei dischi che accettano richieste da 512 byte ma hanno settori più grandi. I filesystem preparati per questi dischi scrivono quasi sempre settori interi.
- La tabella delle partizioni e il filesystem exFAT contano nell'unità del disco: anche la preparazione ne tiene conto, così gli altri sistemi li leggono.
- I dischi SATA con settori da 4096 byte restano esclusi: sono rari e QEMU non li simula.

## Verifica

- Su Linux: tabelle e volumi creati per questi dischi e controllati con `fsck.exfat` ed `e2fsck`.
- In QEMU: scenari `settori-grandi`, con un disco NVMe, e `dischi-esterni`, con un disco USB.
