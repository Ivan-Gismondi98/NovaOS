# Dispositivi

Il kernel non contiene driver: riconosce i dispositivi PCI e ne concede l'uso a programmi isolati. Le scelte e i motivi sono nelle decisioni [0012](../decisions/0012-dispositivi-e-driver.md), [0014](../decisions/0014-isolamento-dei-dispositivi.md), [0112](../decisions/0112-dischi-sata.md) e [0185](../decisions/0185-schede-a-computer-acceso.md).

**L'interfaccia è provvisoria** e provata solo con dispositivi virtuali di QEMU. Non indica compatibilità con hardware fisico.

La scelta, l'avvio e il riavvio dei driver sono descritti in [Gestore dei dispositivi e driver](../drivers/gestore-dei-dispositivi.md).

## Riconoscimento

All'avvio il kernel legge la configurazione PCI Express indicata dal firmware (tabella MCFG) o, nei computer che non l'hanno, quella PCI attraverso due porte del processore. Poi attraversa i collegamenti tra bus e scrive l'elenco sulla seriale. Spegne poi l'accesso alla memoria dei dispositivi, che il firmware può aver lasciato attivo; fanno eccezione le schede grafiche.

Una regione di registri resta esclusa se divide una pagina con un altro dispositivo o se copre aree del processore.

Una regione può cominciare a metà di una pagina: il driver ne riceve l'indirizzo esatto, ma può raggiungere l'intera pagina, dove non c'è altro dispositivo.

## Controller USB usati dal firmware

Il firmware può usare un controller USB 2.0 per far funzionare la tastiera prima del sistema. Alla prima apertura di un controller EHCI il kernel gli chiede di lasciarlo e attende fino a mezzo secondo. Se il firmware non risponde, il kernel lo esclude comunque. Da un controller UHCI lo esclude subito, perché per quel tipo la richiesta non esiste.

## Collegamento a computer acceso

Un thread del kernel segue gli alloggiamenti PCI Express che dichiarano di accettare dispositivi a computer acceso. Attende i loro interrupt, senza controllarli di continuo. Non segue quelli che si dichiarano vuoti pur contenendo un dispositivo: se ne occupa il firmware, e il dispositivo non si può togliere mentre è in uso.

Quando compare un dispositivo, il kernel:

1. accende l'alloggiamento e attende che il dispositivo risponda;
2. gli assegna gli indirizzi, dentro le finestre che il firmware ha lasciato al collegamento;
3. lo aggiunge all'unità che ne isola la memoria;
4. lo consegna al programma iniziale, con lo stesso messaggio usato all'avvio.

Con ogni dispositivo il messaggio indica l'alloggiamento, anche se è lasciato al firmware, e se la memoria è isolata. Il programma iniziale tiene [ferme](../drivers/autorizzazione-delle-schede.md) le schede che si possono togliere finché un amministratore non le autorizza.

Per toglierlo si preme il pulsante dell'alloggiamento. L'handle del dispositivo si segnala: chi lo attende sa che deve lasciarlo. Quando nessuno lo usa più, o dopo 10 secondi, l'alloggiamento si spegne. Se il dispositivo viene tolto senza preavviso, risulta subito perso.

In entrambi i casi il posto torna libero solo quando nessun programma vede più i vecchi registri.

Sono rifiutati, con un messaggio sulla seriale, i dispositivi che contengono altri collegamenti tra bus, quelli che non trovano spazio nelle finestre e quelli che nessuna unità potrebbe isolare.

## Uso da parte di un programma

| Chiamata | Effetto |
|---|---|
| `ReadConfiguration` | Legge la configurazione PCI, per riconoscere il dispositivo. La scrittura non è possibile |
| `OpenDevice` | Inizia l'uso esclusivo |
| `MapRegisters` | Rende accessibili i registri di una regione |
| `MapScreen` | Rende accessibile l'immagine lasciata dal firmware, se la scheda ne ha una |
| `MapDeviceMemory` | Aggiunge memoria contigua condivisa con il dispositivo, contata tra le pagine del processo |
| `AttachMemory`, `DetachMemory` | Consente e toglie al dispositivo una [memoria condivisa](memoria-condivisa.md) tra programmi |
| `ConnectInterrupt` | Collega un interrupt del dispositivo a un evento |
| `ReadPort`, `WritePort` | Legge e scrive un byte del controller PS/2, o un registro di un controller UHCI |

L'handle di un dispositivo ha due diritti: `OPEN` per usarlo e `USE_MEMORY` per fargli raggiungere la memoria. Il secondo serve anche agli interrupt, che sono scritture in memoria.

La **tabella degli interrupt** resta riservata al kernel: chi la modifica può far scrivere il dispositivo ovunque. Le sue pagine mancano tra i registri del programma, che si interrompe se tenta di leggerle. I dispositivi senza tabella (MSI) hanno un solo interrupt, che il kernel imposta nella configurazione PCI.

## Controller PS/2

Il controller di tastiera e mouse dei portatili non è un dispositivo PCI. Il kernel lo cerca all'avvio e, se risponde, lo presenta con un indirizzo che nessun dispositivo può avere, `00:32.0`, e una classe da tastiera. Non ha regioni, interrupt né accesso alla memoria.

Per questo dispositivo `ReadPort` e `WritePort` indicano una delle sue due porte: dati o comandi. Il kernel rifiuta i comandi che non servono a tastiera e mouse, perché lo stesso controller può anche riavviare il computer.

## Registri raggiunti con le porte

I controller USB 1.1 di tipo UHCI non hanno registri in memoria. Un programma non può usare le porte del processore, quindi `ReadPort` e `WritePort` lo fanno al suo posto. Il driver indica regione, posizione e larghezza, e il kernel:

- accetta solo un controller UHCI presente all'avvio, consegnato a quel driver;
- rifiuta ciò che esce dalla regione, che non è allineato o che non è largo 1, 2 o 4 byte;
- non usa mai le porte sotto `0x400`, quelle della configurazione PCI e quelle dichiarate anche da un altro dispositivo.

La scelta e le alternative sono nella decisione [0384](../decisions/0384-porte-usb-1-intel.md).

## Schermo del firmware

Il kernel riconosce la scheda grafica i cui registri contengono l'immagine lasciata dal firmware. Chi la apre senza il diritto `USE_MEMORY` la trova com'era e può ottenere l'immagine con `MapScreen`. Da quel momento il kernel non vi scrive più i propri [messaggi](hal.md#messaggi-sullo-schermo); chi vuole sapere soltanto la forma dell'immagine passa 1 come ultimo argomento, e lo schermo resta al kernel. Quando finisce, la scheda non viene ripristinata, a meno che ne abbia ottenuto i registri. Dopo un ripristino, o l'uso da parte di un driver vero, l'immagine non è più disponibile.

## Fine dell'uso

L'uso finisce quando il programma ha chiuso l'handle e non vede più registri e memoria, quindi al più tardi quando termina, anche per errore o a forza. Il kernel, in quest'ordine:

1. spegne interrupt e accesso alla memoria;
2. ripristina il dispositivo, operazione che interrompe i trasferimenti già partiti;
3. restituisce la memoria condivisa;
4. rende il dispositivo disponibile al programma successivo.

Se il dispositivo non sa ripristinarsi da solo, il kernel ripristina l'intero bus tramite il collegamento che lo precede, ma soltanto se non vi si trova nessun'altra funzione.

Se nemmeno questo è possibile, e il dispositivo ha avuto accesso alla memoria:

- senza isolamento resta spento fino al riavvio, e **quella memoria non viene più riutilizzata**;
- con l'isolamento attivo la memoria torna disponibile, perché il dispositivo non può più raggiungerla, e il dispositivo passa al driver successivo. **Quel driver deve ripristinarlo da sé prima di chiedere memoria**, perché lo trova come il precedente lo ha lasciato.

## Isolamento della memoria

Se il computer ha unità Intel VT-d, AMD-Vi o, su [ARM64](arm64.md), Arm SMMUv3 adatte, il kernel le attiva all'avvio e lo scrive sulla seriale. Possono essere più di una, ognuna per una parte dei dispositivi. Da quel momento:

- un dispositivo raggiunge soltanto la memoria che il suo driver ha ottenuto con `MapDeviceMemory` o collegato con `AttachMemory`;
- un dispositivo che nessuno usa non raggiunge nulla, tranne la scheda grafica: finché mostra l'immagine del firmware raggiunge le aree che questo le ha riservato, mai la memoria del kernel o dei programmi;
- un interrupt arriva solo se è stato assegnato, e solo dal dispositivo a cui è stato assegnato;
- su ARM64 un interrupt è una scrittura in memoria come le altre: ogni dispositivo raggiunge anche la pagina del controller in cui si inviano, e il controller scarta quelli non assegnati a lui;
- a fine uso l'accesso termina prima che la memoria torni disponibile.

Gli accessi rifiutati compaiono sulla seriale alla fine dell'uso, con dispositivo e indirizzo. Per ora non fermano il driver.

L'isolamento resta spento, e il kernel lo segnala, se le unità mancano, se non controllano tutti i dispositivi o se a una manca una funzione necessaria. Per Intel sono la coda dei comandi e il controllo degli interrupt; per AMD il comando che scarta tutte le copie delle tabelle; per Arm le tabelle del primo stadio, la tabella dei dispositivi a due livelli e la lettura attraverso la cache dei processori. In questi casi un driver con il diritto `USE_MEMORY` può far leggere e scrivere al dispositivo tutta la memoria, kernel compreso: va concesso solo a driver fidati.

## Dove si trova

| Parte | Compito |
|---|---|
| `kernel/nova-pci` | Configurazione, regioni, interrupt, ripristino e alloggiamenti, senza `unsafe` |
| `kernel/nova-kernel`: `device.rs` | Uso esclusivo, interrupt e rilascio. In `device/slots.rs`, dispositivi collegati e tolti |
| `kernel/nova-iommu` | Formati e tabelle di Intel VT-d, AMD-Vi e Arm SMMUv3, senza `unsafe` |
| `kernel/nova-kernel`: `isolation.rs` | Memoria e interrupt concessi. In `isolation/`, i registri di Intel, AMD e Arm |
| `kernel/nova-kernel`: `memory.rs` | Registri e memoria condivisa nei processi |
| `userland/nova-rt`: `device.rs` | Funzioni per i driver |
| `drivers/nova-registers` | Lettura e scrittura dei registri e della memoria condivisa |
| `drivers/nova-virtio` | Disposizione dei registri e code dei dispositivi VirtIO, senza dipendere dal sistema |

Regole per chi modifica il kernel:

- Ordine dei blocchi: `DEVICES`, poi la memoria; stato di `Control`, poi `UNIT`, poi la memoria o l'orologio; `INTERRUPTS`, poi lo scheduler.
- Un `Control` si elimina da un thread e senza blocchi: il ripristino dura almeno 100 ms.
- Il kernel non legge né scrive registri per conto di un programma: `UserSpace::translate` li esclude.

## Compatibilità provata

| Dispositivo | Ambiente | Stato |
|---|---|---|
| Generatore di numeri casuali VirtIO 1.x (`1af4:1044`) | QEMU 8.2, macchina Q35 | Registri, interrupt, memoria condivisa e ripristino provati |
| Disco VirtIO 1.x (`1af4:1042`) | QEMU 8.2, macchina Q35 | Lettura, scrittura, svuotamento, errori e sola lettura provati |
| Controller SATA della scheda madre (`8086:2922`) | QEMU 8.2, macchina Q35 | Interrupt MSI, lettura, scrittura, errori e nuovo driver senza ripristino provati |
| Schede di rete Intel 82574L (`8086:10d3`) e 82576 (`8086:10c9`) | QEMU 8.2, macchina Q35 | Interrupt MSI-X, invio, ricezione, cavo scollegato e nuovo driver provati |
| Disco NVMe (`1b36:0010`) | QEMU 8.2, macchina Q35 | Lettura, scrittura, svuotamento ed errori provati |

Nessun altro dispositivo è stato provato.

## Prove

Su Linux: misura delle regioni, collegamenti tra bus, elenchi che si richiudono su sé stessi, tabella degli interrupt fuori posto, ripristino, code VirtIO con risposte incoerenti.

In QEMU, scenario `dispositivi`:

- 50 richieste a un dispositivo vero e proprio, con attesa dell'interrupt;
- uso doppio, diritti mancanti e argomenti errati;
- accesso alla tabella degli interrupt;
- programma che termina, o viene fermato, con richieste in corso: il successivo trova il dispositivo ripristinato e nessuna pagina manca;
- dispositivo senza ripristino, che non viene più concesso, o con l'isolamento viene usato da un altro programma.

Lo scenario `iommu` ripete queste prove con l'isolamento attivo, dopo aver controllato che un driver non riesca a far scrivere il dispositivo in una pagina altrui. `iommu-amd` controlla le stesse regole su un dispositivo collegato direttamente: l'unità AMD di QEMU 8.2 non distingue quelli oltre un collegamento tra bus. `arm64-iommu` ripete quelle di `iommu` con l'unità Arm. `iommu-riservata` controlla le aree riservate alla scheda grafica. `iommu` fallisce se si toglie l'unità, se le tabelle consentono pagine in più o se un interrupt risulta di un altro dispositivo.

Entrambi riescono anche con il kernel ottimizzato e con 1 e 8 processori. `dispositivi` fallisce se si tolgono la protezione della tabella, il ripristino, l'esclusione dei registri dalle copie del kernel o la separazione tra pagine del dispositivo e del processo.

## Limiti attuali

- Isolamento della memoria provato solo con l'unità simulata da QEMU, che è una sola. Con più unità sono provate soltanto le tabelle del firmware.
- Un dispositivo virtuale che dichiara di non rispettare l'isolamento (VirtIO senza `ACCESS_PLATFORM`) lo aggira: decide chi configura la macchina virtuale.
- I driver conoscono gli indirizzi fisici della propria memoria condivisa.
- Interrupt MSI-X e MSI, questi uno solo per dispositivo. Mancano le linee tradizionali.
- Un dispositivo che invia interrupt senza sosta rallenta il sistema: non c'è ancora un freno.
- Dispositivi collegati a computer acceso solo tramite gli avvisi di PCI Express: non quelli gestiti dal firmware con ACPI, né le basi con altri collegamenti al loro interno.
- La rimozione senza preavviso non è provata: QEMU preme sempre il pulsante.
- Ogni collegamento lascia nel kernel una pagina di indirizzi per la tabella degli interrupt.
- Un dispositivo inattivo resta acceso. Tutti si spengono solo con la [sospensione](alimentazione.md#sospensione).
- I trasferimenti in corso si considerano conclusi dopo l'attesa prevista dallo standard.
