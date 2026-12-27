# USB

`drivers/nova-usb-driver` gestisce un controller xHCI con le tastiere, i mouse, le tavolette e i dischi collegati. Le scelte e i motivi sono nelle decisioni [0110](../decisions/0110-tastiere-e-mouse-usb.md) e [0111](../decisions/0111-dischi-usb.md).

Tastiere, mouse e tavolette appaiono come un solo [dispositivo di input](input.md). Il servizio grafico non sa quindi quanti siano, né se arrivano dall'USB. Ogni disco ha invece il [proprio canale](#dischi). **È stato provato solo con i dispositivi simulati da QEMU.**

| Libreria | Compito |
|---|---|
| `drivers/nova-xhci` | Registri, comandi e code del controller |
| `drivers/nova-usb` | Descrizioni con cui un dispositivo si presenta |
| `drivers/nova-hid` | Significato dei dati inviati da tastiere, mouse e tavolette |
| `drivers/nova-usb-storage` | Comandi e risposte dei dischi |
| `drivers/nova-disk-server` | Client, memoria e parti di un disco, in comune con gli altri driver dei dischi |
| `drivers/nova-input-server` | Eventi in attesa e consegna al client, in comune con gli altri driver di input |

## Collegamento

1. Il contatto deve restare stabile per 100 ms, poi il driver ripristina la porta.
2. Il controller assegna al dispositivo un numero e un indirizzo.
3. Il driver legge identità e configurazione, e cerca le interfacce di input.
4. Per ognuna legge la descrizione dei dati, poi comincia a riceverli.

Nel frattempo gli altri dispositivi continuano a funzionare. Se un passo non riesce si ricomincia da capo; dopo più tentativi falliti il dispositivo viene ignorato finché non lo si ricollega. Il registro indica porta, produttore, modello e tipo, oppure il motivo del rifiuto.

Quando un dispositivo viene tolto, i tasti e i pulsanti che teneva premuti risultano rilasciati.

## Dischi

Sono supportate chiavette e dischi esterni che usano il trasporto più diffuso (Bulk-Only) con settori da 512 byte. Si ottengono con il protocollo `nova_block::removable`:

| Richiesta | Effetto |
|---|---|
| `WATCH` | Restituisce un evento, segnalato quando c'è un disco nuovo. Un solo client alla volta |
| `TAKE` | Consegna un disco che nessuno sta usando, con il [protocollo dei dischi](dischi.md) |

- **La prima richiesta decide a che cosa serve un canale.** Chi riceve i tasti non può ottenere un disco, e chi usa un disco non può leggere i tasti. `nova-system` limita il canale prima di consegnarlo al servizio grafico.
- Quando il disco viene tolto, o non risponde per 20 secondi, i canali si chiudono. Se torna è un disco nuovo, da chiedere di nuovo.
- Un disco lento non ferma tastiere, mouse e altri dischi.
- I dati passano da una memoria del driver: il controller non raggiunge mai quella dei client.
- Un errore di lettura riguarda solo la richiesta. Dopo una risposta incoerente il disco viene riconosciuto da capo.

**Il sistema non usa ancora le chiavette da solo**: mancano il collegamento con il gestore dei volumi, i permessi e la parte per l'utente. Un disco va tolto solo dopo lo svuotamento, altrimenti le ultime scritture possono andare perse.

## Dati non affidabili

Un dispositivo USB può essere difettoso o ostile. Lunghezze, posizioni e quantità che dichiara sono controllate prima dell'uso, e ciò che supera i limiti fa rifiutare il dispositivo. Con l'[isolamento della memoria](../kernel/dispositivi.md#isolamento-della-memoria) il controller raggiunge solo quella del suo driver.

Questo non impedisce a un dispositivo di presentarsi come tastiera e di scrivere al posto dell'utente.

## Prove

Su Linux: comandi e risposte dei dischi, anche errati; descrizioni complete, troncate e con ogni byte alterato; dati di tastiere, mouse e tavolette; code del controller che si riempiono e ricominciano.

In QEMU:

- `usb`: 105 tasti, uno per uno; mouse e rotellina; mouse tolto con un pulsante premuto; tavoletta e tastiera collegate a sistema acceso; un concentratore, rifiutato; driver chiuso e riavviato;
- `chiavetta`: settori letti, scritti e riletti, richieste errate, un settore che non si riesce a leggere, tastiera usata mentre il disco è fermo, disco tolto durante le letture e sostituito da uno in sola lettura, canali separati tra input e dischi. A macchina spenta `nova-dev` confronta ogni settore dei due dischi con quello atteso;
- `interazione-usb`: le [finestre](../display/finestre.md) usate con tastiera e mouse USB nel sistema completo.

## Limiti attuali

- I controller che offrono solo interrupt MSI dovrebbero funzionare, ma con l'USB si è provato solo MSI-X.
- Se un controller non può essere ripristinato, dopo un guasto del driver resta spento fino al riavvio del computer.
- I dispositivi dietro un concentratore, anche interno, non vengono riconosciuti.
- Le spie della tastiera non si accendono e gli schermi tattili sono ignorati.
- Se due tastiere hanno lo stesso tasto premuto, il rilascio sulla prima vale per entrambe.
- Al massimo quattro dischi insieme, una richiesta alla volta per ciascuno e solo la prima unità dei lettori con più schede. Un lettore vuoto va ricollegato dopo aver inserito la scheda.
- Il recupero di un canale fermato dal disco è stato provato soltanto con una modifica temporanea del driver, perché il disco di QEMU non lo provoca.
- Mancano il trasporto più veloce dei dischi recenti (UAS), l'audio e ogni altro tipo di dispositivo USB.
