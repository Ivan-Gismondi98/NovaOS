# Dischi esterni

Quando si collega una chiavetta, la sessione dell'utente la vede e ne legge i file. Un programma può anche modificarli, se lo chiede: oggi lo fanno solo le [copie di sicurezza](copie-di-sicurezza.md#copie-automatiche), su ext4. Le scelte e i motivi sono nelle decisioni [0114](../decisions/0114-dischi-esterni.md) e [0123](../decisions/0123-scrittura-fat-exfat.md).

```text
driver USB ── gestore dei dischi esterni ─┬─ servizio dei file ── volume
                                          └─ sessione dell'utente
```

| Parte | Compito |
|---|---|
| `services/nova-system`, `external.rs` | Avvia il gestore, gli consegna i driver USB e lo riavvia se si interrompe |
| `storage/nova-volume-manager` | Lo stesso programma dei [volumi](volumi.md) del sistema, in un processo separato |
| `storage/nova-external-disks` | Libreria per i programmi |
| `storage/nova-fat` | [FAT ed exFAT](filesystem.md#fat-ed-exfat) |
| `storage/nova-ntfs` | [Lettura di NTFS](filesystem.md#ntfs) |

## Uso

La sessione riceve il servizio `dischi-esterni`:

| Richiesta | Effetto |
|---|---|
| `watch` | Restituisce un evento, segnalato quando un disco viene collegato o tolto |
| `volume` | Descrive un volume: identificatore, dimensione, stato e numero del collegamento, che cambia ogni volta che il disco viene collegato |
| `open` | Restituisce un canale verso la cartella principale, in sola lettura |
| `open_to_change` | Lo stesso, anche in scrittura. Non per i volumi NTFS, né per quelli che qualcuno sta usando |
| `close` | Smette di usare il volume, per tutti, e rende permanenti le modifiche: poi si può togliere |
| `share` | Crea un altro collegamento per un programma fidato |

Con [`attach_folder`](../development/libreria-standard.md#servizi) la cartella compare in un percorso scelto dal programma, e i file si leggono con `std::fs`. Quando il disco viene tolto il canale si chiude e ogni operazione dà errore.

## Togliere un disco

- **Chiudere il volume con `close` prima di toglierlo.** Quando `volume` lo descrive come non più in uso, tutto è sul disco.
- Dopo qualche secondo senza modifiche il servizio dei file le rende comunque permanenti. Se il disco viene tolto in quel momento non si perde nulla.
- Se viene tolto prima, le ultime modifiche si possono perdere.

## Che cosa si può leggere

- Tabelle delle partizioni GPT e MBR, e dischi senza partizioni.
- Filesystem FAT12, FAT16, FAT32, exFAT, NTFS ed ext4. Tutti tranne NTFS si possono anche modificare.

Un disco illeggibile non impedisce di usare gli altri.

## Isolamento

- **Un disco preparato da altri può essere ostile.** Lo esaminano solo il gestore dei dischi esterni e il servizio dei file di quel volume, che non raggiungono i dischi del sistema.
- Il gestore non riceve i tasti, anche se la tastiera usa lo stesso driver USB.
- Il sistema non lo attende mai: un disco lento o bloccato non ferma il resto. Dopo un'interruzione il gestore riparte; i volumi vanno riaperti.
- La sessione vede solo i dischi esterni.

I dischi collegati e tolti compaiono nel [registro delle operazioni](../services/registro-delle-operazioni.md), senza nomi né contenuti.

## Prove

Su Linux: FAT con nomi lunghi, cartelle grandi, volumi creati da `mtools`, strutture danneggiate, modifiche casuali e interruzioni; partizioni valide ed errate.

In QEMU:

- `dischi-esterni`: file letti da una partizione FAT16, da una exFAT, da una NTFS e da un disco senza partizioni, scritture rifiutate a chi ha aperto in sola lettura, file creati, rinominati ed eliminati su FAT ed exFAT, disco tolto con un file aperto, disco illeggibile collegato insieme a uno valido;
- `interazione-usb`: nel sistema completo la sessione legge e perde una chiavetta mentre le finestre restano aperte.

Alla fine `nova-dev` controlla il contenuto dei due dischi modificati, anche con `fsck.fat` e `fsck.exfat` se sono installati, e che tutti gli altri siano identici a prima. La scrittura su ext4 si prova nello scenario `copie`.

## Limiti attuali

- Un volume NTFS o ext4 non chiuso correttamente si apre senza completare le modifiche in sospeso: può mostrare file non aggiornati.
- L'utente apre i file con [RustyFiles](../apps/rustyfiles.md), in sola lettura. Le altre [applicazioni](../services/permessi.md) non raggiungono ancora i dischi esterni, nemmeno con il permesso.
- Un disco collegato si riconosce, ma il nome del volume non viene letto.
- Si possono usare al massimo due volumi esterni insieme.
- Provato solo con dischi simulati.
