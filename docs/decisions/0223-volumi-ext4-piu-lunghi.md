# 0223 — Volumi ext4 che si allungano

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 28 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** decisioni [0169](0169-controllo-ext4.md), [0189](0189-volumi-di-un-disco-esterno.md) e [0196](0196-servizio-di-riparazione.md)

## Contesto

Un volume di un disco esterno si poteva creare o eliminare, ma non cambiare di lunghezza. Chi libera dello spazio accanto alle proprie copie di sicurezza doveva spostarle altrove, cancellare il volume e ricrearlo.

Un filesystem ext4 si divide in gruppi, e le descrizioni di tutti i gruppi stanno una dopo l'altra all'inizio del disco e in alcune copie. Più spazio vuol dire più descrizioni. Gli strumenti di Linux lasciano dei blocchi liberi per loro; la libreria con cui NOVA OS crea i volumi no.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Operazioni | **Solo allungare, nello spazio libero subito dopo** | Nessun file si sposta |
| | Anche accorciare e spostare | Si spostano i file: un errore o un'interruzione può costarli tutti. Resta da decidere se serve |
| Formato | **Solo ext4** | È quello delle copie di sicurezza, e NOVA OS ne ha già il controllo completo |
| Posto per le descrizioni | **I blocchi riservati da Linux. Se non ce ne sono, si spostano le mappe e la tabella dei file che stanno in mezzo** | Vale anche per i volumi già creati da NOVA OS. Se in mezzo c'è un file ci si ferma prima, e si dice perché |
| | Riservare i blocchi quando si crea il volume | Non serve ai volumi che esistono già, e richiede di cambiare la libreria esterna |
| Volume in uso | **No: va chiuso** | Più semplice da provare, e il controllo richiede che nessuno scriva |
| Quando si può | **Solo se il controllo completo non trova nulla** | Partire da mappe sbagliate potrebbe coprire dei file |
| Chi lo fa | **Il servizio che ripara i dischi** | È già l'unico programma che scrive direttamente su un volume, ha la memoria per controllarne uno grande e può dire perché rifiuta |
| | Il servizio dei file, avviato dal gestore dei volumi | Provato e scartato: ha pochi MiB di memoria, che bastano fino a qualche decina di GiB |

## Decisione

Come descritto in [Controllo di ext4](../storage/controllo-ext4.md#ingrandimento) e in [Riparazione dei dischi esterni](../storage/riparazione-dischi.md#allungare-un-volume).

L'ordine protegge da un'interruzione: prima si controlla il filesystem, poi si allunga la partizione, poi si ingrandisce il filesystem. In ogni momento la partizione è lunga almeno quanto il filesystem.

## Conseguenze

- Durante l'ingrandimento il filesystem è segnato come da controllare. Se il disco viene tolto, il volume si apre in sola lettura finché non lo si ripara, senza perdere nulla; poi si può ripetere.
- Una partizione allungata non si può accorciare.
- La riparazione controlla ora anche il file interno che elenca i blocchi riservati, che prima lasciava com'era.
- Manca la finestra: dovrà mostrare il volume, la lunghezza nuova e chiedere conferma. È arrivata con la [decisione 0244](0244-finestra-per-allungare.md).

## Verifica

- Su Linux, con `e2fsck` come giudice: cinque tipi di filesystem ingranditi due volte e poi riempiti; un volume da 5 GiB portato a 40, creato da NOVA OS e da Linux, con le strutture spostate; interruzioni durante ogni fase, seguite da riparazione e ripetizione. A mano, un volume di NOVA OS da 900 GiB portato a 1800 in meno di un secondo, su un disco simulato.
- Scenario `riparazione-esterna` in QEMU: un volume da 62 MiB portato a 254, poi riempito oltre la dimensione di prima.
