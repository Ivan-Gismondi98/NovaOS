# RustyFiles

Il programma con cui si aprono, copiano, spostano ed eliminano i file. Le scelte e i motivi sono nelle decisioni [0106](../decisions/0106-rustyfiles.md), [0138](../decisions/0138-scrittura-sui-dischi-esterni.md), [0139](../decisions/0139-anteprime-delle-immagini.md) e [0153](../decisions/0153-archivi-in-rustyfiles.md). Il nome è provvisorio: ne esiste già uno uguale (questione R-03 della specifica).

![RustyFiles in NOVA OS: una lettera con la sua anteprima in NOVA Pure, e una cartella nuova in NOVA Deep Blue con il testo grande](../design/prototipo/nova-os-rustyfiles.jpg)

*Schermate reali in QEMU, affiancate.*

## Uso

| Parte | Che cosa fa |
|---|---|
| Colonna a sinistra | Documenti, dischi esterni collegati e Cestino |
| Schede | Fino a sei cartelle aperte insieme |
| Elenco | Il primo clic sceglie, il secondo apre: una cartella qui, un'immagine in [RustyPhotos](rustyphotos.md). «Scegli più elementi» serve anche con il tocco. Le fotografie JPEG e PNG hanno una miniatura, preparata quando non c'è altro da fare |
| Cerca qui | Trova per nome nella cartella e in quelle che contiene, senza badare a maiuscole e accenti |
| Dalla [ricerca della scrivania](scrivania.md#documenti) | Apre una cartella, sceglie un file nella sua o continua una ricerca. Se la finestra è già in uso, lo fa in un'altra scheda |
| Dettagli | Dimensione, data, inizio dei file di testo e anteprima delle immagini JPEG e PNG, contenuto degli archivi. Anche «Apri», «Comprimi» ed «Estrai» |

| Tasti | Azione |
|---|---|
| Ctrl+C, Ctrl+X, Ctrl+V | Copia, taglia, incolla |
| Ctrl+Z | Annulla |
| Ctrl+A | Sceglie tutto |
| Ctrl+T, Ctrl+W | Apre e chiude una scheda |
| F2, F5, Canc | Rinomina, aggiorna, elimina |
| Alt+Sinistra, Alt+Destra, Alt+Su | Indietro, avanti, cartella superiore |

Ciò che un'altra applicazione aggiunge ai documenti, come un'immagine di [RustyShot](rustyshot.md), compare da solo entro due secondi. Con più di mille elementi, e sui dischi esterni, serve F5.

## Trascinare

![RustyFiles in NOVA OS: una lettera trascinata su una cartella, con la scritta «Sposta in «Viaggi»», e l'elenco dopo lo spostamento](../design/prototipo/nova-os-trascinare.jpg)

*Schermate reali in QEMU, affiancate.*

Gli elementi scelti si trascinano su una cartella dell'elenco, una scheda, Documenti, un disco o il Cestino. Accanto al puntatore si legge che cosa succederà lasciandoli lì.

- **Nello stesso disco si spostano, verso un altro si copiano.** Così l'originale non parte con una chiavetta.
- **Fuori dalla finestra** si trascinano nel [dock](scrivania.md#trascinare-dalle-finestre): una cartella dei documenti accanto al Cestino, per ritrovarla con un clic, e qualsiasi elemento sul Cestino. Durante il passaggio nessun altro programma ne conosce il nome.
- **In un programma per Linux** che può leggere i documenti, per esempio un editor: riceve il percorso di ciò che si lascia sulla sua finestra. L'originale resta al suo posto ([decisione 0385](../decisions/0385-trascinamento-tra-applicazioni.md)).
- **Con le dita** si tiene fermo un elemento per un istante e poi lo si sposta. Se ci si muove subito, l'elenco scorre.
- Dove non si può, per esempio dentro alla cartella stessa o su un disco in sola lettura, lasciarli non fa nulla.
- Esc annulla. Dopo, vale il solito Annulla.

## Riordinare

Da [NOVA Assistant](nova-assistant.md) si chiede «Riordina la cartella Viaggi per data». RustyFiles mostra dove andrebbe ogni file, per tipo o per mese, e sposta solo dopo «Sposta». Riguarda i file di quella cartella, non quelli nelle sue sottocartelle. Restano dov'erano i nomi nascosti e i tipi che non conosce. Ogni riordino confermato è scritto nel file nascosto `.riordini.txt`, tra i documenti. I motivi sono nella [decisione 0382](../decisions/0382-riordino-delle-cartelle.md).

## Che cosa protegge i file

- **Un originale non viene mai modificato.** Uno spostamento lo elimina solo quando la copia è completa, riletta, confrontata e permanente.
- **Una copia compare solo quando è completa.** Fino ad allora ha un nome provvisorio e nascosto. Se il computer si spegne, RustyFiles la elimina quando riapre quella cartella.
- **Nulla viene sostituito.** Se il nome è occupato, il nuovo elemento diventa «lettera (2).txt».
- **Un originale cambiato durante lo spostamento resta dov'è,** e RustyFiles lo dice.
- **Elimina sposta nel Cestino.** Solo l'eliminazione definitiva chiede conferma, e Invio da solo sceglie di non eliminare.
- **Si annullano** copie, spostamenti, nuovi nomi, cartelle create ed eliminazioni, fino alle ultime 50 azioni e finché la finestra resta aperta. Ciò che si annulla dopo una copia finisce nel Cestino.

Il Cestino si apre anche dal [dock](scrivania.md), e la sua icona mostra se contiene qualcosa. È la cartella nascosta `.cestino` nei documenti. Ogni elemento conserva il proprio posto di prima.

## Dischi esterni

![RustyFiles in NOVA OS: una lettera spostata sulla chiavetta «LE MIE FOTO», e la domanda prima di eliminare un file che lì non ha un Cestino](../design/prototipo/nova-os-chiavetta.jpg)

*Schermate reali in QEMU, affiancate.*

- Si copia, si sposta, si rinomina e si crea come nei documenti, su dischi FAT, exFAT ed ext4. Quelli NTFS si possono soltanto leggere.
- **Si possono togliere tra un'azione e l'altra.** Un disco è aperto in scrittura solo durante un'azione. Quando compare «Ora puoi togliere il disco», tutto è già salvato.
- Se un disco viene tolto prima, RustyFiles avvisa che i suoi ultimi file possono mancare.
- **Non hanno un Cestino:** ciò che si elimina è perso, e RustyFiles lo chiede prima.
- Si annullano solo i nuovi nomi e gli spostamenti dentro lo stesso disco.
- Una copia interrotta perché il disco è stato tolto resta nascosta, con un nome che inizia con `.rustyfiles-incompleto-`. La copia successiva nella stessa cartella la elimina.
- **Un disco vuoto o danneggiato si può preparare.** RustyFiles spiega che cosa può contenere, chiede conferma e lo cancella. Nella stessa domanda si può scegliere un nome, e Invio dopo averlo scritto non cancella: serve il pulsante. Poi lo apre, pronto per i file, in formato exFAT. Il comando non compare per i dischi che il sistema sa leggere.
- **Controlla un disco…** apre [RustyDisks](rustydisks.md), che cerca di recuperare i file prima di rinunciarvi. RustyFiles lascia prima i dischi che sta mostrando, e non può riparare.

## Archivi

![RustyFiles in NOVA OS: una cartella compressa in un archivio ZIP, con il suo contenuto, e la stessa cartella estratta](../design/prototipo/nova-os-archivi.jpg)

*Schermate reali in QEMU, affiancate.*

- **Comprimi** crea un archivio ZIP con ciò che è scelto, nella cartella mostrata. Prima di mostrarlo lo decomprime e lo confronta.
- **Estrai** crea un solo elemento nuovo: quello che l'archivio contiene, oppure una cartella con il suo nome.
- Un archivio danneggiato o pericoloso si rifiuta intero, senza lasciare nulla. Lo è, per esempio, se un nome porterebbe un file fuori dalla cartella, o se contiene un collegamento.
- Entrambe le azioni si annullano: il risultato va nel Cestino.

Si estraggono archivi senza password, non compressi o compressi con Deflate, anche oltre 4 GB.

## Diritti

È un'[applicazione del sistema](gestore-delle-applicazioni.md#applicazioni-del-sistema), isolata come le altre. Riceve soltanto:

- i documenti dell'utente, in lettura e scrittura;
- l'accesso ai [dischi esterni](../storage/dischi-esterni.md), che apre solo quando l'utente li sceglie, e in scrittura solo per il tempo di un'azione.

Non vede i dati delle altre applicazioni, i file di un altro utente né quelli del sistema. Chiude un disco esterno quando nessuna scheda lo mostra: finché è aperto, le copie di sicurezza non potrebbero scriverci.

## Prove

Su Linux:

- copie e spostamenti tra dischi interrotti a ogni passo: l'originale o la sua copia completa ci sono sempre, e nessuna copia incompleta ha un nome definitivo;
- nomi occupati, cartelle dentro a sé stesse, originali cambiati nel frattempo, collegamenti, Cestino interrotto o alterato;
- archivi creati ed estratti con interruzioni a ogni passo, archivi di altri programmi, pericolosi, e alterati in ogni loro byte;
- anteprime di immagini girate, trasparenti, troncate e alterate; miniature, rifatte solo se il file cambia;
- la finestra usata con mouse e tastiera su cartelle vere: schede, ricerca, annullamento, conferme, disco tolto, chiusura durante una copia, testo al 200% nella finestra più piccola.

In QEMU, scenario `rustyfiles`, con la vera sessione e una chiavetta USB, confrontando ogni punto dello schermo con l'immagine attesa, tranne le date di oggi:

- `mario`, con il mouse: anteprima di un testo e di una fotografia, due schede, copia dalla chiavetta, ricerca, una cartella compressa ed estratta, eliminazione definitiva; poi sulla chiavetta sposta una lettera, crea una cartella ed elimina un file;
- `anna`, con testo grande: apre con uno schermo tattile virtuale, elimina e annulla con i tasti, trascina una lettera in una cartella, crea e rinomina una cartella; prepara un disco illeggibile, gli dà un nome e vi crea una cartella;
- dopo lo spegnimento, `nova-dev` controlla i file sul disco e quelli sulla chiavetta, compresi quelli non toccati, anche con `fsck.fat` e `fsck.exfat` se sono installati.

**Non provato in QEMU:** uno spegnimento durante una copia, l'avviso per un disco tolto troppo presto, quello per un disco in sola lettura e una preparazione non riuscita, provati solo su Linux.

**Richiede uno schermo tattile fisico:** comodità e precisione del tocco sull'elenco.

## Limiti attuali

- Si aprono soltanto le immagini dei documenti. Degli altri file, e di quelli sui dischi esterni, RustyFiles mostra i dettagli e l'anteprima.
- Gli archivi con password e i formati diversi da ZIP non si aprono. Un archivio non si apre come una cartella.
- Verso altre applicazioni si trascinano solo i documenti, e li ricevono solo i programmi per Linux che possono già leggerli. Una cartella sola va nel dock o nel Cestino. Dai dischi esterni si trascina solo dentro la finestra e sul Cestino.
- I risultati di una ricerca hanno l'icona al posto della miniatura.
- Non hanno un'anteprima i JPEG oltre 32 MiB né, oltre 8 milioni di pixel, quelli progressivi e i PNG a passaggi.
- Un file copiato prende la data della copia: il sistema non sa ancora assegnarne un'altra.
- Un disco che il sistema sa leggere non si può svuotare con un solo comando. Il nome si sceglie solo quando si prepara, non dopo. I volumi si creano con [RustyDisks](rustydisks.md#dividere-un-disco).
- L'elenco mostra 1000 elementi, e la ricerca ne trova al massimo 500.
- La data segue il [fuso orario](impostazioni.md#data-e-ora) con la differenza da UTC di oggi. Per un file scritto a cavallo della mezzanotte nell'altra stagione può essere quella del giorno accanto.
- I file con un nome che inizia con un punto non si vedono.
