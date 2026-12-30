# 0348 — Interrupt dei dispositivi su ARM64

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** REV20, Fase 18; [dispositivi e driver](0012-dispositivi-e-driver.md), [decisione 0297](0297-memoria-e-processori-su-arm64.md)

## Contesto

Un dispositivo PCI invia un interrupt scrivendo un numero a un indirizzo. Su x86-64 il messaggio arriva direttamente a un processore. Su ARM64 dipende dal controller, e senza questa parte nessun driver può funzionare.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Linee di interrupt condivise tra i dispositivi | Nessun controller in più | Per conoscerle serve interpretare il codice AML del firmware; più dispositivi sulla stessa linea |
| GICv2m | Più semplice | Solo su computer con il controller vecchio, che il kernel non usa |
| **ITS, la parte di GICv3 e GICv4 per i messaggi** | Presente nei computer recenti; riconosce il dispositivo che scrive | Richiede memoria e una coda di comandi |

## Decisione

- **ITS**, trovato nella tabella ACPI MADT. La tabella IORT indica con quale numero riconosce ogni dispositivo.
- **Un interrupt appartiene a un dispositivo.** Un altro che inviasse lo stesso messaggio non avrebbe effetto, anche senza un'unità che isoli la memoria.
- **Gli stessi 32 interrupt di x86-64**, assegnati al processore che li chiede.
- **Un solo ITS.** I dispositivi collegati ad altri, nei computer con più gruppi di processori, non ricevono interrupt.
- **Se manca, il kernel lo scrive all'avvio e prosegue.** Un driver che chiede un interrupt riceve l'errore `Unavailable`.
- La memoria affidata al controller non torna mai libera: circa 1 MiB, più 64 KiB per processore.

## Conseguenze

I driver possono essere compilati e provati su ARM64: è il passo successivo. Manca l'isolamento della memoria dei dispositivi (SMMU), quindi un driver deve essere fidato, come su un computer x86-64 senza IOMMU.

La voce della Fase 18 «interrupt dei dispositivi, sospensione e core di tipo diverso» resta da fare: mancano le altre due parti.

## Verifica

`arm64-dispositivi` esegue la stessa prova di x86-64: un programma usa un generatore di numeri casuali virtuale, ne attende gli interrupt, lo abbandona e un altro lo riprende. Spegnendo gli interrupt nel controller, la prova fallisce. La lettura delle tabelle si prova su Linux, anche con dati alterati. QEMU non simula un controller che legge la memoria senza passare dalla cache: quel caso è scritto ma non provato.
