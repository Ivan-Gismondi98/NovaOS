# Controllo e riparazione di ext4

`storage/nova-ext4-check` controlla per intero un filesystem ext4 che nessuno sta usando e corregge ciò che può, senza bisogno di Linux. I motivi delle scelte sono nella [decisione 0169](../decisions/0169-controllo-ext4.md).

Lo usano la [riparazione](../boot/riparazione.md) del sistema e il servizio che ripara i [dischi esterni](riparazione-dischi.md). Per l'utente c'è [RustyDisks](../apps/rustydisks.md).

## Regola

**La riparazione non elimina mai nulla.** Corregge solo ciò che si ricava dal resto del filesystem o da una seconda copia. Se anche un solo file è danneggiato in modo che non si sa più quali blocchi occupa, non scrive niente: potrebbe considerarli liberi, e un nuovo file li coprirebbe. In quel caso si [copiano altrove](#recupero-su-un-altro-disco) i file ancora leggibili, poi si può [eliminare ciò che è perso](#eliminazione-con-conferma), una conferma alla volta.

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

`rescue` copia in una cartella vuota di un altro disco tutto ciò che si legge ancora, poi lo rilegge e lo confronta. `rescue_folder` fa lo stesso con una sola cartella principale. **Non scrive mai sul disco danneggiato.** Funziona anche quando la riparazione si rifiuta, e con un disco di destinazione ext4, FAT o exFAT. Chi lo usa deve scegliere davvero un altro disco.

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

## Eliminazione con conferma

`eliminate` accetta **una sola perdita confermata alla volta**. Chi la chiama mostra prima all'utente la perdita e, con `preview`, ciò che resterebbe. Nulla avviene da solo.

| Danno | Che cosa resta dopo la conferma |
|---|---|
| Contenuto non più raggiungibile per intero | Il file, con le parti leggibili e zeri al posto delle altre |
| Blocchi in comune | Entrambi i file, ognuno con una copia propria. Uno dei due può essere sbagliato |
| Cartella danneggiata | La cartella, con i nomi che si leggono. Il resto torna in `lost+found` |
| Cartella con più nomi, o che contiene sé stessa | Il nome giusto, oppure torna in `lost+found` |
| Nome senza file | Nulla: si elimina solo il nome |
| Attributi non validi | Il file, con gli attributi ancora validi |
| Registro danneggiato | Un registro vuoto. Le modifiche non completate si perdono |
| Collegamento illeggibile, o file senza nome né contenuto | Nulla |

Le protezioni:

- la conferma vale solo per ciò che è stato mostrato: se il file cambia, o la conferma è già stata usata, l'operazione si rifiuta;
- l'operazione si prova prima in memoria: se danneggerebbe un altro file, non si scrive nulla;
- ciò che resta si scrive in blocchi che nessuno usa, e prende il posto di prima con una sola scrittura. Dopo un'interruzione si ripetono esame e conferma;
- il filesystem resta in sola lettura fino alla riparazione, da ripetere dopo l'ultima conferma.

Ogni operazione restituisce una riga di rapporto con data, percorso, danno ed effetto. Chi la chiama la conserva fuori dal disco riparato, se può.

Esame, recupero ed eliminazione sono le prime tre delle quattro tappe della decisione [0193](../decisions/0193-riparazione-che-elimina.md). Della quarta c'è il [servizio](riparazione-dischi.md), manca la finestra.

## Interruzioni

Ogni correzione dipende solo da ciò che è sul disco, quindi dopo un'interruzione si ripete da capo. Intanto il filesystem risulta con errori e si apre in sola lettura.

## Ingrandimento

`is_short` legge solo l'inizio del filesystem e dice se il disco ha spazio che non usa. `plan_growth` controlla per intero il filesystem e prepara il suo ingrandimento fino alla fine del disco, senza scrivere. `apply` lo esegue. Lo usa il servizio che [allunga i volumi esterni](riparazione-dischi.md#allungare-un-volume). I motivi delle scelte sono nella [decisione 0223](../decisions/0223-volumi-ext4-piu-lunghi.md).

- Si parte solo da un filesystem senza alcun problema.
- Nessun file si sposta. Se manca il posto per le descrizioni dei gruppi nuovi si spostano le mappe e le tabelle che lo occupano. Se lo occupa un file, il filesystem cresce solo fin dove le descrizioni bastano.
- Lo spazio nuovo conta solo quando tutto ciò che lo descrive, copie comprese, è sul disco.
- Dopo un'interruzione il filesystem si apre in sola lettura. La riparazione lo sistema senza perdere nulla, alla lunghezza di prima o a quella nuova, e l'ingrandimento si può ripetere.

## Prove

Su Linux, con `e2fsck` come giudice indipendente:

- dischi integri creati da Linux, anche con blocchi piccoli, senza extent e senza somme di controllo, e da NOVA OS: nessun falso allarme;
- ogni tipo di danno della prima tabella, confrontando il contenuto di tutti i file prima e dopo;
- un'interruzione a ogni scrittura, seguita da una nuova riparazione;
- fino a tre byte cambiati a caso nelle strutture: 150 volte per ognuno dei cinque dischi, 12 in `cargo nova check`. Nessun danno sfuggito, nessuna riparazione respinta da `e2fsck`, nessun file perso, e l'elenco delle perdite mai vuoto quando la riparazione si rifiuta;
- percorsi, dimensioni e parti leggibili di file, cartelle e attributi danneggiati apposta;
- recupero su ext4 e exFAT di dischi integri, con danni a caso, con settori illeggibili e con cartelle che si contengono a vicenda: ogni file è uguale all'originale oppure compare nel rapporto, e il disco di partenza non cambia mai;
- eliminazione di ogni tipo di perdita, anche con danni a caso: poi `e2fsck` non trova errori e manca solo ciò che è stato confermato;
- filesystem di cinque tipi ingranditi e poi riempiti, da 5 a 40 GiB con le strutture spostate, e interrotti in ogni fase;
- un'interruzione a ogni scrittura dell'eliminazione, e conferme vecchie o già usate;
- destinazione piena, che si interrompe o che non accetta un nome.

`cargo nova fuzz ext4-riparazione`, `ext4-recupero` ed `ext4-eliminazione` provano anche dischi preparati apposta per trarre in inganno. In QEMU, nello scenario `recupero` il disco perde le mappe dello spazio libero dei dati e l'elenco dei blocchi di un file. Il supporto indica quel file, copia gli altri su un secondo disco virtuale, si rifiuta di procedere senza conferma, poi elimina e ripara. `e2fsck` e Linux controllano entrambi i dischi.

## Limiti attuali

- Il contenuto dei file non ha somme di controllo: se cambia, ext4 non se ne accorge.
- Un filesystem sotto i 128 MiB, con blocchi da 4 KiB, non ha una seconda copia della descrizione.
- Senza somme di controllo, come nei dischi preparati da sistemi vecchi, alcuni valori sbagliati della descrizione non si riconoscono.
- Rifiuta i filesystem che usano funzioni non previste, come cifratura e quote.
- L'eliminazione usa spazio libero: se il disco è pieno si rifiuta. La prova in memoria arriva a 256 MiB di blocchi in comune, poi si rifiuta.
- Non può sistemare gli altri file interni di ext4, né un registro di cui non si conosce più la posizione. In quel caso si rifiuta.
- Un file rimasto senza nome torna in `lost+found` con il suo numero: non si prova a indovinare quale nome avesse, perché potrebbe essere quello di un altro.
- Se la descrizione di un file è alterata, i permessi tornano quelli del solo proprietario.
- L'elenco delle perdite si ferma a 10 000 problemi, e a 64 percorsi per file. Se un settore non si legge, l'esame si interrompe: il recupero invece prosegue.
- Le parti di un file mai scritte non si distinguono da quelle perse.
- In memoria tiene le mappe dell'intero disco: circa 32 MiB per ogni TiB, più qualche decina di byte per file. La durata su un disco grande non è stata misurata.
- Un filesystem si ingrandisce ma non si accorcia, e solo mentre nessuno lo usa.
- Il recupero non conserva date, permessi e attributi. Un file con più nomi si copia una volta per ognuno.
- Il recupero non può sapere se il contenuto di un file era già sbagliato, e non riprende da dove si era interrotto.
- Se entrambe le copie della descrizione del filesystem sono perse, non si recupera nulla.
- Provato solo con dischi simulati.
