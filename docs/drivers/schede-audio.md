# Schede audio

Una scheda audio riproduce e registra suono. Chi la usa parla sempre lo stesso protocollo, `drivers/nova-sound`, qualunque sia il driver. Oggi ne esiste uno, `drivers/nova-sound-driver`, per la scheda virtuale VirtIO di QEMU. I programmi usano `drivers/nova-sound-port`. Le scelte e i motivi sono nella decisione [0045](../decisions/0045-schede-audio.md).

Mixer, volume e permesso del microfono spettano al [servizio audio](../audio/servizio-audio.md), non al driver. Per ora il sistema completo non avvia questo driver, che si usa solo nelle prove. Nessuna scheda fisica è supportata.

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

## Limiti attuali

- Una sola uscita e un solo ingresso per scheda, un solo formato, nessun avviso quando si collegano le cuffie.
- Una copia per ogni periodo.
- In QEMU, se il driver viene interrotto di colpo mentre suona, la scheda virtuale può scrivere pochi byte in memoria non più sua: vedere la decisione 0045.
- Ritardo e interruzioni del suono non sono ancora misurati: in una macchina emulata direbbero poco.
