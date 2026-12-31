# USB

`drivers/nova-usb-driver` gestisce un controller xHCI, EHCI, OHCI o UHCI con le tastiere, i mouse, le tavolette, i dischi, i dispositivi audio e i concentratori collegati. Le scelte e i motivi sono nelle decisioni [0110](../decisions/0110-tastiere-e-mouse-usb.md), [0111](../decisions/0111-dischi-usb.md), [0113](../decisions/0113-concentratori-usb.md), [0184](../decisions/0184-cuffie-e-casse-usb.md), [0278](../decisions/0278-porte-usb-2-senza-controller-3.md), [0334](../decisions/0334-porte-usb-1.md) e [0384](../decisions/0384-porte-usb-1-intel.md).

Tastiere, mouse e tavolette appaiono come un solo [dispositivo di input](input.md). Il servizio grafico non sa quindi quanti siano, né se arrivano dall'USB. Ogni disco e ogni dispositivo audio ha invece il proprio canale. **È stato provato solo con i dispositivi simulati da QEMU.**

| Libreria | Compito |
|---|---|
| `drivers/nova-xhci` | Registri, comandi e code del controller |
| `drivers/nova-ehci`, `drivers/nova-ohci`, `drivers/nova-uhci` | Registri ed elenchi dei controller USB 2.0 e 1.1 dei computer meno recenti |
| `drivers/nova-usb-engine` | Comandi e lavori che quei controller non sanno eseguire da soli |
| `drivers/nova-usb` | Descrizioni con cui un dispositivo si presenta; richieste ai concentratori e stato delle loro porte |
| `drivers/nova-hid` | Significato dei dati inviati da tastiere, mouse e tavolette |
| `drivers/nova-usb-storage` | Comandi e risposte dei dischi |
| `drivers/nova-usb-audio` | Descrizioni, regolazioni e formati dei dispositivi audio |
| `drivers/nova-sound-server` | Client e porte di una scheda audio, in comune con il driver delle schede interne |
| `drivers/nova-disk-server` | Client, memoria e parti di un disco, in comune con gli altri driver dei dischi |
| `drivers/nova-input-server` | Eventi in attesa e consegna al client, in comune con gli altri driver di input |

## Collegamento

1. Il contatto deve restare stabile per 100 ms, poi il driver ripristina la porta.
2. Il controller assegna al dispositivo un numero e un indirizzo.
3. Il driver legge identità e configurazione, e cerca le interfacce di input.
4. Per ognuna legge la descrizione dei dati, poi comincia a riceverli.

Nel frattempo gli altri dispositivi continuano a funzionare. Se un passo non riesce si ricomincia da capo; dopo più tentativi falliti il dispositivo viene ignorato finché non lo si ricollega. Il registro indica porta, produttore, modello e tipo, oppure il motivo del rifiuto.

Quando un dispositivo viene tolto, i tasti e i pulsanti che teneva premuti risultano rilasciati.

## Computer meno recenti

Prima del 2012 circa le porte USB 2.0 passavano da un controller EHCI. Il driver è lo stesso: `nova-usb-engine` esegue comandi e trasferimenti al posto di un controller xHCI, e controlla a intervalli se sono finiti. Prima di usarlo il kernel chiede al firmware di [lasciarlo](../kernel/dispositivi.md#controller-usb-usati-dal-firmware).

Un controller EHCI usa solo dispositivi veloci. Tastiere e mouse passano da un concentratore interno, nei computer dal 2009 circa, oppure da un secondo controller in quelli precedenti:

| Secondo controller | Dove | Driver |
|---|---|---|
| OHCI | Computer con circuiti AMD, NVIDIA, SiS e altri | `nova-ohci` |
| UHCI | Computer con circuiti Intel e VIA | `nova-uhci` |

I registri di un controller UHCI non sono in memoria: il driver chiede al kernel di [leggerli e scriverli](../kernel/dispositivi.md#registri-raggiunti-con-le-porte).

## Concentratori

Le porte di un concentratore si usano come quelle del controller, anche con più concentratori in fila. Nel registro una porta è indicata con il percorso: `8.2.3` è la porta 3 del concentratore collegato alla porta 2 di quello collegato alla porta 8 del controller.

Il driver accende le porte, le esamina una volta e poi aspetta gli avvisi del concentratore. Quando questo viene tolto, spariscono anche i dispositivi collegati, a partire dai più lontani.

I limiti sono quattro concentratori insieme, cinque in fila e quindici porte ciascuno. Oltre, il registro indica il motivo del rifiuto.

## Dischi

Sono supportate chiavette e dischi esterni che usano il trasporto più diffuso (Bulk-Only) con settori da 512 o [4096 byte](dischi.md#settori-da-4096-byte). Si ottengono con il protocollo `nova_block::removable`:

| Richiesta | Effetto |
|---|---|
| `WATCH` | Restituisce un evento, segnalato quando c'è un disco nuovo. Un solo client alla volta |
| `TAKE` | Consegna un disco che nessuno sta usando, con il [protocollo dei dischi](dischi.md) |

- **La prima richiesta decide a che cosa serve un canale.** Chi riceve i tasti non può ottenere un disco, e chi usa un disco non può leggere i tasti. `nova-system` limita il canale prima di consegnarlo al servizio grafico.
- Quando il disco viene tolto, o non risponde per 20 secondi, i canali si chiudono. Se torna è un disco nuovo, da chiedere di nuovo.
- Un disco lento non ferma tastiere, mouse e altri dischi.
- I dati passano da una memoria del driver: il controller non raggiunge mai quella dei client.
- Un errore di lettura riguarda solo la richiesta. Dopo una risposta incoerente il disco viene riconosciuto da capo.

Il sistema apre le chiavette da solo, in sola lettura: vedi [Dischi esterni](../storage/dischi-esterni.md). Chi scrive su un disco deve chiederne lo svuotamento prima che venga tolto, altrimenti le ultime scritture possono andare perse.

## Cuffie, casse e microfoni

Sono supportati i dispositivi della classe audio 1.0 che accettano 48000 campioni al secondo, con uno o più canali e campioni da 16, 24 o 32 bit. Si ottengono come i dischi, con il protocollo `nova_sound::removable`, e poi si usano come ogni altra [scheda audio](schede-audio.md). Li riceve solo il [servizio audio](../audio/servizio-audio.md), che li usa appena vengono collegati.

1. Il driver legge il nome del dispositivo, cerca nella descrizione un'uscita e un ingresso adatti, toglie il muto e porta il volume al livello neutro.
2. Il suono si accende solo quando qualcuno lo usa: fino ad allora il dispositivo non occupa il collegamento e il microfono non ascolta.
3. Il controller ha sempre pronti da 10 a 25 millisecondi di suono. Se un programma è in ritardo riceve silenzio.
4. Un dispositivo con un orologio proprio comunica quanti campioni consuma, e il driver si adegua.

Se il dispositivo smette di rispondere viene riconosciuto da capo. I limiti sono due dispositivi audio insieme per controller, con un'uscita e un ingresso ciascuno.

## Dati non affidabili

Un dispositivo USB può essere difettoso o ostile. Lunghezze, posizioni e quantità che dichiara sono controllate prima dell'uso, e ciò che supera i limiti fa rifiutare il dispositivo. Con l'[isolamento della memoria](../kernel/dispositivi.md#isolamento-della-memoria) il controller raggiunge solo quella del suo driver.

Questo non impedisce a un dispositivo di presentarsi come tastiera e di scrivere al posto dell'utente.

## Prove

Su Linux: comandi e risposte dei dischi, anche errati; descrizioni e formati dei dispositivi audio; descrizioni complete, troncate e con ogni byte alterato; dati di tastiere, mouse e tavolette; code del controller che si riempiono e ricominciano; controller EHCI, OHCI e UHCI simulati.

In QEMU:

- `usb`: 105 tasti, uno per uno; mouse e rotellina; mouse tolto con un pulsante premuto; tavoletta e tastiera collegate a sistema acceso; tastiera dietro un concentratore, mouse dietro due, concentratore tolto con un pulsante del mouse premuto; driver chiuso e riavviato;
- `chiavetta`: settori letti, scritti e riletti, richieste errate, un settore che non si riesce a leggere, tastiera usata mentre il disco è fermo, disco tolto durante le letture e sostituito da uno in sola lettura dietro un concentratore, canali separati tra input e dischi. A macchina spenta `nova-dev` confronta ogni settore dei due dischi con quello atteso;
- `chiavetta-usb2`: le stesse prove dei dischi con un controller EHCI, senza concentratore;
- `usb1` e `chiavetta-usb1`: le prove di `usb` e `chiavetta` con un controller OHCI. Quello di QEMU esegue un solo pacchetto alla volta: finché un disco non risponde anche la tastiera attende, e torna a funzionare quando il driver rinuncia al disco, dopo 20 secondi. La seconda prova controlla questo. Un controller vero serve gli altri dispositivi anche nel frattempo;
- `usb1-intel` e `chiavetta-usb1-intel`: le stesse prove con un controller UHCI. Il driver chiede anche porte fuori dal proprio dispositivo, e il kernel le rifiuta;
- `sistema-usb2`: avvio del sistema da una chiavetta collegata a un controller EHCI;
- `audio-usb`: cuffie che suonano per intero, vengono tolte e sostituite mentre un programma suona; ogni brano esce, campione per campione, dal dispositivo previsto;
- `interazione-usb`: le [finestre](../display/finestre.md) usate con tastiera e mouse USB nel sistema completo, dove la sessione legge anche una chiavetta e i suoni di sistema escono da un paio di cuffie USB.

## Limiti attuali

- I controller che offrono solo interrupt MSI dovrebbero funzionare, ma con l'USB si è provato solo MSI-X.
- Su un controller EHCI, OHCI o UHCI l'audio USB non funziona.
- I dispositivi lenti dietro un concentratore USB 2.0 sono provati solo su Linux, con un controller simulato.
- Se un controller non può essere ripristinato, dopo un guasto del driver resta spento fino al riavvio del computer.
- QEMU simula solo concentratori della versione 1.1. Quelli più recenti seguono le specifiche, ma non sono mai stati provati, e una loro porta finita in errore richiede di ricollegare il dispositivo.
- Le spie della tastiera non si accendono e gli schermi tattili sono ignorati.
- Se due tastiere hanno lo stesso tasto premuto, il rilascio sulla prima vale per entrambe.
- Al massimo quattro dischi insieme, una richiesta alla volta per ciascuno e solo la prima unità dei lettori con più schede. Un lettore vuoto va ricollegato dopo aver inserito la scheda.
- Il recupero di un canale fermato dal disco è stato provato soltanto con una modifica temporanea del driver, perché il disco di QEMU non lo provoca.
- Il microfono USB e i dispositivi audio con un orologio proprio sono provati solo su Linux, con dati simulati: quello di QEMU sa solo riprodurre.
- Mancano il trasporto più veloce dei dischi recenti (UAS), le classi audio 2.0 e 3.0, i tasti del volume sulle cuffie e ogni altro tipo di dispositivo USB.
