# Dischi esterni

Quando si collega una chiavetta, la sessione dell'utente la vede e ne legge i file. Un programma può anche modificarli, se lo chiede: oggi lo fanno [RustyFiles](../apps/rustyfiles.md#dischi-esterni) e le [copie di sicurezza](copie-di-sicurezza.md#copie-automatiche), queste su ext4. Le scelte e i motivi sono nelle decisioni [0114](../decisions/0114-dischi-esterni.md), [0123](../decisions/0123-scrittura-fat-exfat.md) e [0125](../decisions/0125-nome-dei-volumi-e-modifiche-perse.md).

```text
driver USB ── gestore dei dischi esterni ─┬─ servizio dei file ── volume
                                          └─ sessione dell'utente
```

| Parte | Compito |
|---|---|
| `services/nova-system`, `external.rs` | Avvia il gestore, gli consegna i driver USB e i dischi arrivati a computer acceso, e lo riavvia se si interrompe |
| `storage/nova-volume-manager` | Lo stesso programma dei [volumi](volumi.md) del sistema, in un processo separato |
| `storage/nova-external-disks` | Libreria per i programmi |
| `storage/nova-fat` | [FAT ed exFAT](filesystem.md#fat-ed-exfat) |
| `storage/nova-ntfs` | [Lettura di NTFS](filesystem.md#ntfs) |
| `storage/nova-volume-name` | Nome di un volume, letto senza aprirlo |
| `storage/nova-disk-format` | [Preparazione di un disco](#preparare-un-disco) |

## Uso

La sessione riceve il servizio `dischi-esterni`:

| Richiesta | Effetto |
|---|---|
| `watch` | Restituisce un evento, segnalato quando un disco viene collegato o tolto |
| `volume` | Descrive un volume: identificatore, dimensione, stato e numero del collegamento, che cambia ogni volta che il disco viene collegato |
| `name` | Legge il nome del volume, vuoto se non ne ha |
| `open` | Restituisce un canale verso la cartella principale, in sola lettura |
| `open_to_change` | Lo stesso, anche in scrittura. Non per i volumi NTFS, né per quelli che qualcuno sta usando |
| `close` | Smette di usare il volume, per tutti, e rende permanenti le modifiche: poi si può togliere |
| `disk` | Descrive un disco, anche vuoto o illeggibile: dimensione, stato e numero del collegamento |
| `prepare` | **Cancella un disco** e vi crea un volume vuoto |
| `free_area` | Descrive uno spazio libero di un disco |
| `create_volume` | Crea un volume vuoto in uno spazio libero |
| `delete_volume` | **Elimina un volume** e i suoi file |
| `room` | Dice quanto può diventare lungo un volume ext4, senza toccare gli altri |
| `extend` | Allunga la partizione di un volume ext4. Serve il diritto di riparare: il filesystem lo ingrandisce poi il [servizio che ripara](riparazione-dischi.md#allungare-un-volume) |
| `losses` | Dice quante volte si sono perse modifiche, e su quale volume l'ultima |
| `repair` | Affida un volume ext4 a chi lo [ripara](riparazione-dischi.md): intanto nessun altro lo può usare. Serve un diritto a parte |
| `share` | Crea un altro collegamento per un programma fidato, senza il diritto di riparare |
| `share_repair` | Lo stesso, con il diritto di riparare: solo per il programma che ripara |

Con [`attach_folder`](../development/libreria-standard.md#servizi) la cartella compare in un percorso scelto dal programma, e i file si leggono con `std::fs`. Quando il disco viene tolto il canale si chiude e ogni operazione dà errore.

Il nome l'ha scelto chi ha preparato il disco: aiuta a riconoscerlo, ma non garantisce nulla. Non contiene caratteri di controllo né caratteri che invertono la direzione del testo, e occupa al massimo 96 byte.

## Togliere un disco

- **Chiudere il volume con `close` prima di toglierlo.** Quando `volume` lo descrive come non più in uso, tutto è sul disco.
- Dopo qualche secondo senza modifiche il servizio dei file le rende comunque permanenti. Se il disco viene tolto in quel momento non si perde nulla.
- Se viene tolto prima, le ultime modifiche si possono perdere. Il gestore segnala allora l'evento di `watch` e il numero di `losses` aumenta: l'utente va avvisato.

## Preparare un disco

`prepare` cancella un disco esterno intero e vi crea una tabella GPT con un solo volume vuoto. I motivi delle scelte sono nella [decisione 0124](../decisions/0124-preparazione-dei-dischi.md).

| Formato | Uso | Disco più piccolo |
|---|---|---|
| exFAT | File da scambiare con altri computer | 16 MiB |
| ext4 | Copie di sicurezza | 64 MiB |

- **Prima di chiamarlo si mostra all'utente quale disco è e che cosa contiene, e si attende la conferma.**
- La richiesta indica disco, collegamento e dimensione: se intanto il disco è stato sostituito viene rifiutata.
- Viene rifiutata anche se un volume del disco è in uso, se il disco è protetto o se è troppo piccolo.
- Lavora un processo separato, e lo stato del disco dice quando ha finito.
- La tabella si scrive per ultima: dopo un'interruzione il disco risulta vuoto, e si può ripetere.
- I vecchi file non si vedono più, ma i loro dati non vengono sovrascritti.

## Dividere un disco

`create_volume` e `delete_volume` cambiano un volume alla volta e non toccano gli altri. I motivi delle scelte sono nella [decisione 0189](../decisions/0189-volumi-di-un-disco-esterno.md).

- **Prima di `delete_volume` si mostra all'utente quale volume è e che cosa contiene, e si attende la conferma.**
- La richiesta indica il disco e il collegamento, come per `prepare`: se intanto è cambiato viene rifiutata.
- Il disco deve avere una tabella GPT intatta, e nessuno dei suoi volumi deve essere in uso.
- Un volume nuovo inizia e finisce a un multiplo di 1 MiB. Il più piccolo occupa 14 MiB in exFAT e 62 MiB in ext4.
- Il volume nuovo si scrive prima di aggiungerlo alla tabella: dopo un'interruzione il disco è come prima.
- Della tabella esistono due copie, cambiate una dopo l'altra: almeno una resta sempre valida.
- Un volume ext4 si può [allungare](riparazione-dischi.md#allungare-un-volume) nello spazio libero che lo segue. Nessun volume si accorcia o si sposta.

## Che cosa si può leggere

- Tabelle delle partizioni GPT e MBR, e dischi senza partizioni.
- Filesystem FAT12, FAT16, FAT32, exFAT, NTFS ed ext4. Tutti tranne NTFS si possono anche modificare.

Un disco illeggibile non impedisce di usare gli altri.

## Dischi interni collegati a computer acceso

Un disco NVMe o VirtIO, o i dischi di un controller SATA, collegati quando il sistema è già avviato diventano dischi esterni: si usano come una chiavetta. Il disco del sistema si cerca solo tra quelli presenti all'avvio, quindi un disco aggiunto non può prenderne il posto. I motivi sono nella decisione [0191](../decisions/0191-dischi-a-computer-acceso.md).

Dopo un riavvio del computer il disco è già presente, e non compare più tra quelli esterni.

## Isolamento

- **Un disco preparato da altri può essere ostile.** Lo esaminano solo il gestore dei dischi esterni e il servizio dei file di quel volume, che non raggiungono i dischi del sistema.
- Il gestore non riceve i tasti, anche se la tastiera usa lo stesso driver USB.
- Il sistema non lo attende mai: un disco lento o bloccato non ferma il resto. Dopo un'interruzione il gestore riparte; i volumi vanno riaperti.
- La sessione vede solo i dischi esterni. Se il sistema è [partito da una chiavetta](../boot/avvio-da-chiavetta.md), quella non compare.

I dischi collegati e tolti compaiono nel [registro delle operazioni](../services/registro-delle-operazioni.md), senza nomi né contenuti.

## Prove

Su Linux: FAT con nomi lunghi, cartelle grandi, volumi creati da `mtools`, strutture danneggiate, modifiche casuali e interruzioni; dischi preparati da 16 MiB a 4 TiB; partizioni valide ed errate; nomi di volumi creati dagli strumenti di Linux, assenti o alterati.

In QEMU:

- `dischi-esterni`: file letti da una partizione FAT16, da una exFAT, da una NTFS e da un disco senza partizioni, scritture rifiutate a chi ha aperto in sola lettura, file creati, rinominati ed eliminati su FAT ed exFAT, nomi dei volumi, disco tolto con un file aperto e durante una scrittura, disco illeggibile collegato insieme a uno valido, poi preparato in ext4 e in exFAT, infine diviso in più volumi, e un volume riservato a chi lo ripara;
- `riparazione-esterna`: un disco danneggiato [esaminato e riparato](riparazione-dischi.md);
- `interazione-usb`: nel sistema completo la sessione legge e perde una chiavetta mentre le finestre restano aperte;
- `schede-a-caldo`: la sessione legge gli stessi file da un disco NVMe collegato a computer acceso, poi tolto;
- `rustyfiles`: l'utente sposta, crea ed elimina file su una chiavetta, e prepara un disco illeggibile.

Alla fine `nova-dev` controlla il contenuto dei tre dischi modificati, anche con `fsck.fat` e `fsck.exfat` se sono installati, e che tutti gli altri siano identici a prima. La scrittura su ext4 si prova nello scenario `copie`.

## Limiti attuali

- Un volume NTFS o ext4 non chiuso correttamente si apre senza completare le modifiche in sospeso: può mostrare file non aggiornati.
- L'utente apre i file con [RustyFiles](../apps/rustyfiles.md). Le altre [applicazioni](../services/permessi.md) non raggiungono ancora i dischi esterni, nemmeno con il permesso.
- [RustyFiles](../apps/rustyfiles.md) prepara il disco intero; i volumi si creano e si eliminano con [RustyDisks](../apps/rustydisks.md#dividere-un-disco).
- Con FAT le lettere accentate del nome compaiono come `_`. Un disco preparato da RustyFiles non ha un nome: si sceglie creando un volume con [RustyDisks](../apps/rustydisks.md#dividere-un-disco).
- Si possono usare al massimo due volumi esterni insieme.
- Un disco interno aggiunto che non risponde entro un secondo si ignora, finché non viene ricollegato.
- Provato solo con dischi simulati. Non sono provati un controller SATA aggiunto a computer acceso, perché QEMU non permette di collegarvi dischi, né il riavvio del gestore mentre è presente un disco interno aggiunto.
