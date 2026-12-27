# Filesystem

NOVA OS usa ext4 per la prima versione, tramite la libreria Rust `rsext4`. Dai [dischi esterni](dischi-esterni.md) legge anche [FAT](#fat). Il confronto con le alternative è nella [decisione 0018](../decisions/0018-filesystem.md).

I programmi non usano queste librerie direttamente, ma il [servizio dei file](servizio-dei-file.md).

## Dove si trova

| Parte | Compito |
|---|---|
| `storage/nova-vfs` | Interfaccia comune dei filesystem e regole dei nomi |
| `storage/nova-filesystem` | ext4 dietro quell'interfaccia |
| `storage/nova-fat` | FAT12, FAT16 e FAT32, in sola lettura |
| `third_party/rsext4` | Copia corretta della libreria |

Chi usa i file dipende solo da `nova-vfs`: si può aggiungere o cambiare filesystem senza modificare i programmi.

## Regole

- **Le modifiche diventano permanenti con `sync`.** Dopo uno spegnimento improvviso resta tutto ciò che precede l'ultimo `sync` riuscito. Di ciò che segue può restare una parte.
- **La struttura del filesystem resta coerente** anche senza `sync`: al primo uso si completano da sole le modifiche registrate.
- **Un file rimosso resta utilizzabile** finché chi lo usa non lo rilascia.
- **Un errore del disco durante una scrittura** ferma le modifiche finché il filesystem non viene riaperto.
- **I nomi sono byte**, al massimo 255, senza `/`. I nomi `.` e `..` non sono validi, così un percorso non può uscire dalla propria cartella.

## FAT

- Solo lettura: ogni modifica dà un errore.
- I nomi lunghi si leggono come li hanno scritti gli altri sistemi. Maiuscole e minuscole non contano.
- Un file o una cartella con una struttura danneggiata dà un errore; gli altri restano leggibili.
- Le date non hanno un fuso orario: valgono come se fossero UTC.

## Prove

Su Linux, con dischi in memoria. `e2fsck`, lo strumento ufficiale di ext4, controlla ogni risultato: una libreria che verifica solo sé stessa non dimostra la compatibilità.

- Operazioni ed errori, su filesystem creati da Linux e da NOVA.
- Cartelle con 900 file, elencate anche a pezzi.
- Disco pieno, protetto, guasto, troppo piccolo o con altro contenuto.
- 150 dischi danneggiati a caso: possono dare errori, non interrompere il programma.
- 60 dischi con otto interruzioni ciascuno, mentre si creano, spostano ed eliminano cartelle, anche durante il ripristino precedente.
- 90 spegnimenti in punti casuali, anche con cartelle grandi e a disco pieno. Le scritture non ancora svuotate si perdono in parte e in qualsiasi ordine.
- Interruzioni in ogni momento della chiusura.

Le prove falliscono se si ignora l'ordine degli svuotamenti o se si toglie una delle correzioni a `rsext4`.

## Cache

`rsext4` conserva in memoria, per ogni filesystem, blocchi, file e mappe usati di recente. Le modifiche passano dal registro di ext4 e raggiungono il disco al più tardi con `sync`.

Lo spazio di ciò che si elimina risulta subito libero, ma si riusa solo quando l'eliminazione è permanente. Se manca, il filesystem conclude le modifiche e riprova da solo.

## Limiti attuali

- ext4 controlla le proprie strutture, non il contenuto dei file. Snapshot e compressione mancano.
- Collegamenti simbolici e file speciali compaiono negli elenchi, ma non si possono usare.
- Ogni lettura aggiorna la data di accesso, quindi causa anche scritture.
- Un'operazione alla volta per filesystem.
- La riparazione di un filesystem danneggiato richiede `e2fsck` su Linux.
- Prove solo su dischi simulati, mai su hardware reale.
