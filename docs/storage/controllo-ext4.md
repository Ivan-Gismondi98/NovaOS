# Controllo e riparazione di ext4

`storage/nova-ext4-check` controlla per intero un filesystem ext4 che nessuno sta usando e corregge ciò che può, senza bisogno di Linux. I motivi delle scelte sono nella [decisione 0169](../decisions/0169-controllo-ext4.md).

Lo usa la [riparazione](../boot/riparazione.md) del sistema. **Manca ancora il programma per l'utente.**

## Regola

**Non elimina mai nulla.** Corregge solo ciò che si ricava dal resto del filesystem o da una seconda copia. Se anche un solo file è danneggiato in modo che non si sa più quali blocchi occupa, non scrive niente: potrebbe considerarli liberi, e un nuovo file li coprirebbe. In quel caso si [copiano altrove](#recupero-su-un-altro-disco) i file ancora leggibili.

## Ciò che corregge

| Danno | Da dove viene il valore giusto |
|---|---|
| Descrizione del filesystem o di un gruppo | Seconda copia, all'inizio del secondo gruppo |
| Modifiche rimaste in sospeso | Registro di ext4, completato prima di ogni altro controllo |
| Mappe e conteggi dello spazio libero | Tutti i file e le cartelle |
| Numero di collegamenti, cartella superiore, tipo negli elenchi | Tutte le cartelle |
| Dimensione e spazio occupato di un file | I suoi blocchi |
| File o cartella senza un nome | Torna in `lost+found`, con il suo numero |
| Somma di controllo di una struttura ancora coerente | Si ricalcola |

Nell'ultimo caso qualcosa è cambiato, ma non si sa che cosa: può essere una data, o una lettera di un nome.

## Ciò che segnala soltanto

- Un file di cui non si conoscono più i blocchi, o due file con lo stesso blocco.
- Una cartella con una struttura non valida, o un nome che nell'indice non si troverebbe.
- Un nome che indica un file inesistente.
- Attributi aggiuntivi o registro danneggiati.

## Ciò che si perderebbe

Quando un danno non si può correggere, `losses` elenca i file e le cartelle coinvolti, uno per uno. Legge soltanto: anche le modifiche rimaste in sospeso si completano in memoria.

| Danno | Che cosa si sa |
|---|---|
| Contenuto non più raggiungibile per intero | Dimensione, e quanti byte si trovano ancora |
| Blocchi in comune | Dimensione, e gli altri file coinvolti |
| Cartella danneggiata | Quanti nomi si leggono ancora |
| Nome senza file, attributi non validi | Il percorso. Il contenuto del file non è coinvolto |
| Registro danneggiato | Solo questo: il resto si conosce dopo averlo risolto |

Ogni file porta tutti i suoi percorsi. Se una cartella superiore è persa, il percorso comincia da ciò che resta. Se la descrizione del file è cambiata, la dimensione non viene indicata, perché può essere sbagliata.

## Recupero su un altro disco

`rescue` copia in una cartella vuota di un altro disco tutto ciò che si legge ancora, poi lo rilegge e lo confronta. **Non scrive mai sul disco danneggiato.** Funziona anche quando la riparazione si rifiuta, e con un disco di destinazione ext4, FAT o exFAT. Chi lo usa deve scegliere davvero un altro disco.

| Nella cartella | Contenuto |
|---|---|
| `File` | File e cartelle, nella stessa posizione di prima |
| `Senza nome` | Ciò che nessuna cartella contiene più, con il suo numero |
| `Rapporto.txt` | Quanto è stato copiato, e ogni file da controllare |

Il rapporto elenca:

- i file copiati in parte, con i byte recuperati: al posto di ciò che manca ci sono zeri;
- i file con blocchi in comune o con la descrizione alterata, che possono essere sbagliati;
- le cartelle leggibili solo in parte e i nomi senza file;
- i file che il disco di destinazione non accetta, perché manca lo spazio o sono troppo grandi: gli altri si copiano lo stesso;
- i file con un nuovo nome, perché il disco non accetta il loro;
- i collegamenti simbolici, con il percorso a cui portano, e gli elementi speciali, che non si copiano.

Un settore illeggibile non ferma la copia e non si prova a leggerlo due volte: un disco guasto impiega secondi per ognuno e può peggiorare. Dopo 100 000 gruppi di settori illeggibili il disco si considera scollegato.

Esame e recupero sono le prime due delle quattro tappe della decisione [0193](../decisions/0193-riparazione-che-elimina.md). Seguiranno l'eliminazione con una conferma per ogni file e la finestra per l'utente.

## Interruzioni

Ogni correzione dipende solo da ciò che è sul disco, quindi dopo un'interruzione si ripete da capo. Intanto il filesystem risulta con errori e si apre in sola lettura.

## Prove

Su Linux, con `e2fsck` come giudice indipendente:

- dischi integri creati da Linux, anche con blocchi piccoli, senza extent e senza somme di controllo, e da NOVA OS: nessun falso allarme;
- ogni tipo di danno della prima tabella, confrontando il contenuto di tutti i file prima e dopo;
- un'interruzione a ogni scrittura, seguita da una nuova riparazione;
- fino a tre byte cambiati a caso nelle strutture: 150 volte per ognuno dei cinque dischi, 12 in `cargo nova check`. Nessun danno sfuggito, nessuna riparazione respinta da `e2fsck`, nessun file perso, e l'elenco delle perdite mai vuoto quando la riparazione si rifiuta;
- percorsi, dimensioni e parti leggibili di file, cartelle e attributi danneggiati apposta;
- recupero su ext4 e exFAT di dischi integri, con danni a caso, con settori illeggibili e con cartelle che si contengono a vicenda: ogni file è uguale all'originale oppure compare nel rapporto, e il disco di partenza non cambia mai;
- destinazione piena, che si interrompe o che non accetta un nome.

`cargo nova fuzz ext4-riparazione` ed `ext4-recupero` provano anche dischi preparati apposta per trarre in inganno. In QEMU, nello scenario `recupero` il disco perde anche le mappe dello spazio libero dei dati, e il supporto le ricostruisce. Prima danneggia una cartella in una copia in memoria, e controlla che l'elenco indichi solo quella. Da quella copia recupera i file su un secondo disco virtuale, che poi si rilegge da Linux.

## Limiti attuali

- Il contenuto dei file non ha somme di controllo: se cambia, ext4 non se ne accorge.
- Un filesystem sotto i 128 MiB, con blocchi da 4 KiB, non ha una seconda copia della descrizione.
- Senza somme di controllo, come nei dischi preparati da sistemi vecchi, alcuni valori sbagliati della descrizione non si riconoscono.
- Rifiuta i filesystem che usano funzioni non previste, come cifratura e quote.
- Non elimina i nomi che non portano a nulla e non separa due file con blocchi in comune: serve una scelta dell'utente, prevista dalla decisione [0193](../decisions/0193-riparazione-che-elimina.md) e non ancora realizzata.
- L'elenco delle perdite si ferma a 10 000 problemi, e a 64 percorsi per file. Se un settore non si legge, l'esame si interrompe: il recupero invece prosegue.
- Le parti di un file mai scritte non si distinguono da quelle perse.
- In memoria tiene le mappe dell'intero disco: circa 32 MiB per ogni TiB, più qualche decina di byte per file. La durata su un disco grande non è stata misurata.
- Il recupero non conserva date, permessi e attributi. Un file con più nomi si copia una volta per ognuno.
- Il recupero non può sapere se il contenuto di un file era già sbagliato, e non riprende da dove si era interrotto.
- Se entrambe le copie della descrizione del filesystem sono perse, non si recupera nulla.
- Provato solo con dischi simulati.
