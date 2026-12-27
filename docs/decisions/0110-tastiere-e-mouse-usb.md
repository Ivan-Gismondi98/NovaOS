# 0110 — Tastiere e mouse USB

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** DO, Fasi 6 e 12; decisioni [0012](0012-dispositivi-e-driver.md), [0057](0057-dispositivi-di-input.md) e [0088](0088-dischi-nvme.md); specifiche xHCI 1.2, USB 2.0 e 3.2, HID 1.11

## Contesto

NOVA OS riceveva tasti e movimenti solo dai dispositivi virtuali di QEMU. Quasi tutti i computer fissi hanno tastiera e mouse USB, e molti portatili li collegano nello stesso modo al loro interno.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Processi | **Un processo per ogni controller, che riconosce anche tastiere e mouse** | Meno passaggi tra un tasto e lo schermo, e nessun protocollo in più. Chi controlla il controller vede comunque tutto ciò che vi passa |
| | Un processo per il controller e uno per ogni dispositivo | Limita il danno di un difetto nella lettura dei dispositivi. Da rivalutare quando si aggiungeranno altri tipi |
| Presentazione | **Tutti i dispositivi di un controller appaiono come uno solo** | Collegare un mouse a sistema acceso funziona senza cambiare il servizio grafico |
| Controller | **Solo xHCI, USB 3** | È l'unico presente nei computer dell'ultimo decennio, e gestisce anche i dispositivi USB 1 e 2 |
| Codice | **Librerie proprie: `nova-xhci`, `nova-usb`, `nova-hid`** | Le parti necessarie sono poche. Le ultime due non contengono codice `unsafe` e si provano su Linux con dati alterati |
| | Una libreria esterna | Va adattata a memoria e interrupt concessi dal kernel, che sono la parte delicata |
| Formato dei tasti | **Quello descritto dal dispositivo** | Copre anche rotellina, pulsanti aggiuntivi e tavolette. Il formato ridotto previsto per il firmware non li ha |
| Ripristino | **Anche tramite il collegamento PCI, se il dispositivo è l'unico che si trova dietro** | Molti controller non sanno ripristinarsi da soli, e un driver interrotto non potrebbe ripartire |

## Decisione

Il driver `usb` accetta i dispositivi PCI di classe 0c.03 con interfaccia 30 e parla il protocollo `nova-input`. Ogni collegamento procede a passi, senza fermare i dispositivi già in uso. Un dispositivo che non risponde viene riprovato e poi ignorato, finché non lo si ricollega.

La parte comune ai driver di input diventa `drivers/nova-input-server`. Un driver può indicare a `nova-driver` quando vuole essere richiamato, con `deadline`.

Il ripristino tramite il collegamento lo esegue solo il kernel, dopo aver verificato all'avvio che nessun'altra funzione si trovi sullo stesso bus.

## Conseguenze

- Le finestre si usano con tastiera e mouse USB simulati, anche collegati a sistema acceso.
- **Nessun dispositivo vero è stato provato.** Per i controller che offrono solo interrupt MSI, o integrati e senza ripristino proprio, vedere la decisione [0112](0112-dischi-sata.md).
- Mancano spie della tastiera e schermi tattili. I dischi USB sono nella decisione [0111](0111-dischi-usb.md), i concentratori nella [0113](0113-concentratori-usb.md).
- Come negli altri sistemi, qualunque dispositivo si presenti come tastiera può scrivere. Un'eventuale richiesta di conferma va decisa insieme alla grafica.

## Verifica

Prove delle tre librerie e di `nova-pci` su Linux; scenari `usb` e `interazione-usb` in QEMU.
