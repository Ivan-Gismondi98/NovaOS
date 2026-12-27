# Schede audio

Una scheda audio riproduce e registra suono. Chi la usa parla sempre lo stesso protocollo, `drivers/nova-sound`, qualunque sia il driver. `drivers/nova-sound-driver` usa le schede interne, con una parte per ogni [famiglia](#schede-riconosciute); cuffie e casse USB appartengono al [driver USB](usb.md#cuffie-casse-e-microfoni). I programmi usano `drivers/nova-sound-port`. Le scelte e i motivi sono nelle decisioni [0045](../decisions/0045-schede-audio.md) e [0183](../decisions/0183-schede-audio-hda.md).

Mixer, volume e permesso del microfono spettano al [servizio audio](../audio/servizio-audio.md), non al driver.

## Schede riconosciute

| Scheda | Numero o classe PCI | Dove si trova | Provata |
|---|---|---|---|
| VirtIO 1.x | `1af4:1059` | Macchine virtuali | In QEMU |
| Intel HDA | Classe `04:03`, di ogni produttore | Quasi tutti i computer x86 | Solo simulata da QEMU |

### Intel HDA

Registri, codec e memoria sono in `drivers/nova-hda`, che si prova anche su Linux.

Una scheda HDA è composta da un controller, uguale per tutti, e da uno o più **codec**, che contengono convertitori, mixer e prese e sono diversi in ogni computer. All'avvio il driver:

1. ripristina la scheda e chiede a ogni codec di descriversi;
2. cerca il percorso più breve tra ogni uscita analogica e un convertitore, se possibile diverso per ciascuna;
3. per registrare sceglie il microfono del computer, poi quello esterno, poi l'ingresso di linea;
4. apre i soli ingressi che servono, al volume che non altera il suono.

Il codec avvisa quando si collegano le cuffie, e gli altoparlanti tacciono finché non si tolgono.

La scheda percorre in continuazione una memoria di 32 periodi e segnala la fine di ognuno. Un periodo suonato torna silenzioso, così un ritardo si sente come una pausa e non come un suono ripetuto. Se la fila si svuota nel mezzo di un suono, il driver riprende 40 millisecondi più avanti: una pausa sola invece di molte, finché dura il ritardo. Prima di ogni periodo rilegge la posizione della scheda, per non scrivere dove è già passata; registrando, scarta un periodo che la scheda ha ricominciato a scrivere durante la copia. Dopo tre secondi di silenzio la scheda si ferma.

## Uso

| Richiesta | Risposta |
|---|---|
| Descrizione | Se la scheda può riprodurre e registrare |
| Apertura in una direzione | Una **porta**: memoria condivisa con una fila di 32 periodi e due eventi |

Il suono ha un solo formato: 48000 campioni al secondo, due canali, 16 bit con segno. Un periodo contiene 240 campioni per canale, cioè 5 millisecondi.

Ogni direzione è di un solo client alla volta; gli altri ricevono `BUSY`. Se lo stesso client apre di nuovo la porta, la precedente smette di funzionare. La direzione torna libera quando il client la chiude, con `close` o lasciando il canale.

**Riprodurre.** La scheda suona i periodi appena li riceve. `waiting` indica quanti devono ancora uscire: chi vuole un ritardo basso ne tiene pochi in attesa, chi teme interruzioni ne tiene di più, fino a 160 millisecondi. Se la fila si svuota la scheda tace e riprende con il periodo successivo. Chiudere la porta interrompe subito il suono: per farlo uscire tutto si attende che `waiting` sia zero.

**Registrare.** La registrazione comincia con l'apertura. Se il client non legge in tempo perde periodi interi, mai parti di un periodo.

## Sicurezza

- La scheda raggiunge solo la memoria del driver, mai quella del client. Con l'[isolamento della memoria](../kernel/dispositivi.md#isolamento-della-memoria) lo garantisce l'hardware.
- I contatori scritti dall'altra parte si controllano prima dell'uso. Un client che scrive valori impossibili perde la porta; il driver continua.
- Chi raggiunge il driver può registrare dal microfono: spetta solo al servizio audio, mai a un'applicazione.

## Prove

Su Linux: ordine e contenuto della fila, posti occupati fino alla conclusione, contatori che ripartono da zero, contatori e messaggi impossibili.

In QEMU, scenario `audio`, senza usare le schede del computer. La prima scheda virtuale scrive il suono in un file, la seconda registra da un file:

- tre brani riprodotti, anche dopo una pausa e con un driver sostituito: al termine il file li contiene interi, nell'ordine e campione per campione;
- un brano di un secondo non dura molto meno di un secondo;
- suono registrato uguale all'originale, con la perdita di soli periodi interi quando il client non legge;
- porta occupata, sostituita e lasciata a un altro client, richieste errate e contatori impossibili;
- driver chiuso mentre suona: quello successivo riparte senza errori.

Lo scenario `audio-hda` ripete le stesse prove con due schede Intel HDA. Poiché non si fermano mai, le pause tra i campioni non contano.

Su Linux si provano anche codec disposti come in un portatile, collegati in cerchio, con risposte a caso, e il ritardo di chi suona.

## Limiti attuali

- Nessuna scheda fisica è mai stata provata. Alcuni portatili richiedono comandi particolari, che mancano.
- Una sola uscita e un solo ingresso per scheda, un solo formato. Non si può scegliere tra altoparlanti e cuffie.
- Mancano l'audio su HDMI e i microfoni digitali collegati a un processore separato.
- Una copia per ogni periodo.
- In QEMU, se il driver viene interrotto di colpo mentre suona, la scheda virtuale può scrivere pochi byte in memoria non più sua: vedere la decisione 0045.
- Ritardo e interruzioni sono misurati solo in QEMU, tramite il servizio audio: vedere la decisione [0049](../decisions/0049-tempo-reale-per-l-audio.md).
