# 0278 — Porte USB dei computer senza controller 3.0

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 29 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** Fase 7 della roadmap; decisioni [0110](0110-tastiere-e-mouse-usb.md), [0111](0111-dischi-usb.md), [0113](0113-concentratori-usb.md) e [0160](0160-avvio-da-chiavetta.md); specifica Enhanced Host Controller Interface 1.0

## Contesto

Il driver `usb` conosceva solo i controller xHCI, diffusi dal 2012 circa. I computer precedenti hanno controller EHCI per l'USB 2.0. Lì il firmware avvia NOVA OS dalla chiavetta, ma poi il sistema non la ritrova e si ferma.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Programma | Lo stesso driver `usb` | Tastiere, dischi e concentratori si riconoscono e si usano allo stesso modo |
| Struttura | `drivers/nova-ehci` legge le code e i comandi già preparati per xHCI, li esegue su un controller EHCI e restituisce gli stessi eventi | Il resto del driver, già provato, non cambia |
| Arrivo dei dati | Il driver controlla le code ogni mezzo millisecondo durante i trasferimenti, ogni 4 se attende una tastiera o un mouse, ogni 100 a riposo | Questi controller hanno di solito solo la linea di interrupt condivisa, che il kernel non gestisce |
| Consegna dal firmware | Il kernel la chiede alla prima apertura del controller e attende al massimo mezzo secondo | Il firmware usa il controller per la tastiera. Passa dalla configurazione PCI, che un driver non può scrivere |
| Registri | Il kernel accetta regioni non allineate a una pagina, se nessun altro dispositivo occupa la stessa pagina | I registri EHCI occupano 1 KiB, e il firmware li può mettere ovunque |

## Alternative

- **Un secondo driver completo.** Ripeterebbe dischi, tastiere e concentratori, e occuperebbe un altro dei file caricati all'avvio, che sono al limite.
- **Uno strato comune nuovo sotto entrambi i controller.** Più ordinato, ma avrebbe richiesto di riscrivere la parte xHCI, già provata.

## Conseguenze

- Le cuffie USB non funzionano su questi controller: servirebbero trasferimenti a tempo, che `nova-ehci` non ha.
- I dispositivi più lenti dell'USB 2.0 collegati direttamente al computer richiedono un altro controller, UHCI o OHCI. I driver sono nelle decisioni [0384](0384-porte-usb-1-intel.md) e [0334](0334-porte-usb-1.md). Sui computer dal 2009 circa passano invece da un concentratore interno, che `nova-ehci` gestisce ma che QEMU non simula.

## Verifica

Prove di `drivers/nova-ehci` su Linux con un controller simulato. In QEMU, `chiavetta-usb2` e `sistema-usb2` ripetono le prove dei dischi e dell'avvio da chiavetta con un controller EHCI. Mai provato su un computer fisico.
