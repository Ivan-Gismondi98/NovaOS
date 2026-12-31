# 0384 — Porte USB 1.1 con controller UHCI

- **Stato:** Da rivedere
- **Data:** 31 dicembre 2026
- **Approvata da:** proposta durante il lavoro notturno delegato il 30 dicembre 2026
- **Riferimenti:** Fase 7 della roadmap; decisioni [0277](0277-tastiera-e-touchpad-ps2.md), [0278](0278-porte-usb-2-senza-controller-3.md) e [0334](0334-porte-usb-1.md); specifica UHCI 1.1

## Contesto

Nei computer con circuiti Intel o VIA precedenti al 2009 circa, tastiere e mouse USB passano da un controller UHCI. I suoi registri non sono in memoria: si raggiungono solo con le porte di I/O del processore, che nessun programma di NOVA OS può usare. La decisione 0334 aveva rimandato la scelta, perché riguarda la sicurezza.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Accesso alle porte | Il kernel legge e scrive al posto del driver, un registro alla volta, con le chiamate `ReadPort` e `WritePort` che servono già al controller PS/2 | Nessun programma riceve porte: può chiedere solo i registri del dispositivo che gli è stato consegnato |
| Dispositivi | Solo quelli che si dichiarano controller UHCI, presenti all'avvio | Agli altri le porte non servono. In alcuni, attraverso le porte, si cambia la tabella degli interrupt, che resta riservata al kernel |
| Porte escluse | Quelle sotto `0x400`, quelle della configurazione PCI e quelle dichiarate anche da un altro dispositivo | Appartengono alla scheda madre o permettono di comandare altri dispositivi |
| Forma della richiesta | Regione, posizione e larghezza, mai il numero della porta. Il kernel controlla lunghezza e allineamento | Un driver non può nemmeno indicare una porta di altri |
| Firmware | Il kernel gli impedisce di usare il controller alla prima apertura | Il registro è nella configurazione PCI, che i driver non possono scrivere |
| Programma | Lo stesso driver `usb`, con la nuova libreria `nova-uhci` e l'esecutore di comandi di EHCI e OHCI | Dispositivi, indirizzi e avvisi sono uguali |
| Trasferimenti lunghi | Al massimo 127 pacchetti pronti per volta, poi se ne preparano altri | Un controller UHCI vuole una descrizione per ogni pacchetto, e quelle di un lavoro intero occuperebbero molta memoria |

### Porte raggiungibili

Un controller UHCI ha una sola regione di porte, la 4, lunga 32 byte: comandi, stato, interrupt, millisecondo corrente, indirizzo degli elenchi e due porte USB. L'inizio lo assegna il firmware e il driver non può spostarlo, perché la configurazione PCI è di sola lettura per ogni programma. Le porte raggiungibili sono quindi quelle dall'inizio della regione ai 31 byte successivi, e soltanto quelle.

| Tentativo | Chi lo impedisce |
|---|---|
| Usare le istruzioni `in` e `out` | Il processore: i programmi non hanno alcun permesso sulle porte, e chi ci prova viene interrotto |
| Chiedere al kernel una posizione oltre la fine, non allineata o a cavallo della fine | Il kernel, in `Control::device_port`: confronta posizione e larghezza con la lunghezza letta dal dispositivo all'avvio |
| Chiedere un'altra regione | Il kernel: nelle altre non ci sono porte utilizzabili |
| Chiedere le porte di un altro dispositivo | Il kernel: servono il suo handle e la classe UHCI. Ogni driver riceve solo il proprio dispositivo dal gestore |
| Usare una regione che il firmware ha collocato su porte della scheda madre, della configurazione PCI o di un altro dispositivo | Il kernel, all'avvio: la scarta, e il controller non si può usare |

Attraverso quei registri il driver comanda soltanto il controller. La memoria che il controller può raggiungere resta decisa dal kernel, come per ogni dispositivo, dove il computer può [isolarla](../kernel/dispositivi.md#isolamento-della-memoria).

## Alternative

- **Consentire al programma le sole porte del suo controller,** con la mappa dei permessi del processore: evita una chiamata al kernel per ogni registro. La mappa però va cambiata a ogni passaggio tra programmi, e un errore concederebbe porte a chi non deve averne. Il driver legge pochi registri, e quel tempo non pesa.
- **Mettere il driver nel kernel:** contrario alla struttura del sistema.
- **Lasciare quei computer senza tastiera USB:** nessun rischio nuovo. Funzionerebbe solo dove il firmware la presenta come PS/2.

## Conseguenze

- I permessi di un driver restano limitati al proprio dispositivo. Un programma continua a non poter usare le porte da solo (invariante P-4).
- L'audio USB non funziona su questi controller, come su EHCI e OHCI.
- Senza un'unità che isoli la memoria, frequente in computer così vecchi, il controller può raggiungerla tutta, come ogni altro dispositivo.

- Le prove con questo controller hanno mostrato tre difetti del driver `usb`, corretti per tutti i controller. Un errore arrivato durante la rimozione di un dispositivo faceva togliere quello collegato subito dopo al suo posto. Un nuovo tentativo su una porta USB 2.0 o 1.1 già attiva saltava il ripristino. Il driver chiedeva memoria prima di aver fermato il controller, che poteva così proseguire per qualche istante i lavori precedenti.

## Verifica

Vedere [Prove](../drivers/usb.md#prove). Mai provato su un computer fisico.
