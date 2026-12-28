# Riparazione dei dischi esterni

`storage/nova-disk-repair` è il programma che esamina e ripara un volume ext4 di un disco esterno per conto di una finestra. Usa il [controllo di ext4](controllo-ext4.md), che spiega che cosa si corregge, si recupera e si elimina. I motivi delle scelte sono nella [decisione 0196](../decisions/0196-servizio-di-riparazione.md).

La finestra è [RustyDisks](../apps/rustydisks.md).

## Diritti

- Riceve soltanto i dischi esterni, con il diritto di ripararli, e una cartella dei documenti. Non vede altri file, la rete o le finestre.
- La finestra riceve soltanto il canale verso il servizio: non raggiunge mai il disco.
- Le applicazioni che usano i [dischi esterni](dischi-esterni.md), come RustyFiles, non possono riparare: il loro collegamento non lo permette.
- Durante la riparazione nessun altro può aprire il volume, né preparare o dividere il suo disco.

## Avvio

Chi avvia la finestra usa `nova_disk_repair::client::command`: restituisce il comando del servizio e il canale `Repairs` da consegnare. Il servizio finisce quando il canale si chiude, dopo aver concluso ciò che stava scrivendo sul disco.

## Richieste

Ogni richiesta ha subito una risposta. Un lavoro prosegue per conto suo: la finestra rilegge `State` finché `phase` torna `Ready`, poi guarda `failure`. I tipi sono in `protocol.rs`.

| Richiesta | Effetto |
|---|---|
| `Examine` | Prende il volume e lo esamina, senza modificarlo |
| `State` | Lavoro in corso, esito dell'ultimo, numero di problemi e di perdite, byte copiati, presenza di copie di sicurezza |
| `Loss`, `Path` | Una perdita, e uno dei suoi percorsi. Si leggono per posizione: possono essere migliaia |
| `Rescue` | Copia altrove ciò che si legge: nei documenti o su un altro disco |
| `Preview` | Prova in memoria a eliminare una perdita e descrive che cosa resterebbe. Dà un biglietto |
| `Eliminate` | **Elimina** ciò che il biglietto descrive, poi ripete l'esame |
| `Repair` | Corregge ciò che si può senza perdere nulla, poi ripete l'esame |
| `Extend` | [Allunga il volume](#allungare-un-volume), poi ripete l'esame |
| `Stop` | Interrompe esame, recupero o anteprima. I lavori che scrivono sul disco danneggiato arrivano in fondo |
| `Close` | Lascia il volume |
| `Report`, `Folder` | Nome del rapporto e della cartella dell'ultimo recupero |

## Che cosa deve fare la finestra

- Chiedere una conferma per ogni perdita, mostrando prima i percorsi e il risultato di `Preview`. Non deve offrire un «Elimina tutto».
- Avvisare se `rescue` è assente o non è completo. Con `too_large` diverso da zero alcuni file non sono stati copiati perché mancava lo spazio.
- Avvisare se `backups` indica che sul disco ci sono copie di sicurezza.
- Se `is_pending` è vero, chiedere prima `Repair`: completa le modifiche rimaste in sospeso.
- Se `is_partial` è vero, dire che altre perdite si conosceranno solo dopo aver risolto queste.
- Dopo `Changed`, rileggere l'elenco e mostrare di nuovo ciò che si sta per perdere.

I percorsi possono contenere qualunque byte: vanno adattati prima di mostrarli.

## Allungare un volume

`Extend` porta un volume ext4 a una lunghezza nuova, usando lo spazio libero subito dopo. I file restano dove sono. I motivi delle scelte sono nella [decisione 0223](../decisions/0223-volumi-ext4-piu-lunghi.md).

1. La finestra legge con `ExternalDisks::room` fin dove si può arrivare, **mostra volume e lunghezza nuova e chiede conferma**.
2. `Examine` prende il volume. Se trova problemi `Extend` viene rifiutata: prima si ripara.
3. `Extend` controlla che il filesystem possa crescere, allunga la partizione e poi [ingrandisce il filesystem](controllo-ext4.md#ingrandimento).

- Gli altri volumi del disco devono essere chiusi. Il numero del collegamento cambia, l'identificatore no.
- `Full` significa che non c'è posto per descrivere altro spazio: non è cambiato nulla.
- Se alla fine `phase` è `Idle` il volume non è più preso: va esaminato di nuovo.
- Se il disco viene tolto a metà, si ripetono `Examine`, `Repair` se serve, e `Extend` con la stessa lunghezza. Che ce ne sia bisogno lo dice `State::is_short`: il filesystem è integro, più corto del volume e può crescere.

## Protezioni

- Il biglietto vale una volta sola, solo per l'ultima anteprima, e scade a ogni nuovo lavoro. Se il disco è cambiato dopo l'anteprima, non si elimina nulla.
- Prima di ogni eliminazione il servizio scrive nel rapporto che cosa sta per fare, e dopo com'è andata. Se il rapporto non si può scrivere, non elimina.
- Un recupero sullo stesso disco si rifiuta, anche verso un altro volume.
- Fino alla fine la cartella del recupero si chiama «Recupero N (incompleto)». Un recupero nuovo non tocca i precedenti.
- Se uno dei due dischi viene tolto il lavoro si ferma e lo segnala. Una volta ricollegato, si riparte dall'esame.

## Prove

Su Linux, con dischi danneggiati da `debugfs` e controllati da `e2fsck`: percorso completo, biglietti inventati, ripetuti o vecchi, disco cambiato dopo l'anteprima, disco che sparisce a ogni scrittura di un'eliminazione, recupero ed esame interrotti, rapporto che non si può scrivere, 700 file danneggiati insieme, file con parti in comune. Volumi allungati, anche dopo un'interruzione, e lunghezze errate.

In QEMU:

- `riparazione-esterna`: su tre dischi USB, richieste errate, destinazione troppo piccola, recupero con il disco tolto da una parte e poi dall'altra, eliminazione con il disco tolto, tre conferme, riparazione. Su un quarto disco, un volume da 62 MiB allungato a 254 e poi riempito. Alla fine `e2fsck` controlla i dischi, e i file intatti e quelli recuperati sono uguali agli originali;
- `dischi-esterni`: diritto di riparare, volume riservato e ripreso alla fine.

## Limiti attuali

- Solo volumi ext4 di dischi esterni. Per il disco del sistema c'è il [supporto avviabile](../boot/riparazione.md).
- Un volume alla volta. Un recupero interrotto ricomincia da capo.
- Il servizio non può verificare che l'utente abbia confermato: lo garantisce la finestra.
- Se il computer si spegne durante un'eliminazione, il rapporto dice quale era iniziata: per sapere com'è andata si ripete l'esame.
- Un file con un nome che non è in UTF-8 si recupera con un altro nome.
- Usa al massimo 512 MiB di memoria. La durata su un disco grande non è stata misurata.
- Provato solo con dischi simulati.
