# Filesystem

NOVA OS usa ext4 per la prima versione, tramite la libreria Rust `rsext4`. Sui [dischi esterni](dischi-esterni.md) legge e scrive anche [FAT ed exFAT](#fat-ed-exfat), e legge [NTFS](#ntfs). Il confronto con le alternative è nella [decisione 0018](../decisions/0018-filesystem.md).

I programmi non usano queste librerie direttamente, ma il [servizio dei file](servizio-dei-file.md).

## Dove si trova

| Parte | Compito |
|---|---|
| `storage/nova-vfs` | Interfaccia comune dei filesystem e regole dei nomi |
| `storage/nova-filesystem` | ext4 dietro quell'interfaccia |
| `storage/nova-fat` | FAT12, FAT16, FAT32 ed exFAT |
| `storage/nova-ntfs` | NTFS, in sola lettura |
| `third_party/rsext4` | Copia corretta della libreria |

Chi usa i file dipende solo da `nova-vfs`: si può aggiungere o cambiare filesystem senza modificare i programmi.

## Regole

- **Le modifiche diventano permanenti con `sync`.** Dopo uno spegnimento improvviso resta tutto ciò che precede l'ultimo `sync` riuscito. Di ciò che segue può restare una parte.
- **La struttura del filesystem resta coerente** anche senza `sync`: al primo uso si completano da sole le modifiche registrate.
- **Un file rimosso resta utilizzabile** finché chi lo usa non lo rilascia.
- **Un errore del disco durante una scrittura** ferma le modifiche finché il filesystem non viene riaperto.
- **I nomi sono byte**, al massimo 255, senza `/`. I nomi `.` e `..` non sono validi, così un percorso non può uscire dalla propria cartella.

## FAT ed exFAT

Si apre in sola lettura con `mount`, e per modificarlo con `mount_to_change`. I motivi delle scelte sono nella [decisione 0123](../decisions/0123-scrittura-fat-exfat.md).

- I nomi lunghi si leggono come li hanno scritti gli altri sistemi. Maiuscole e minuscole non contano.
- Non si possono creare nomi che Windows rifiuta, come `a:b`, `CON` o quelli che finiscono con un punto.
- **Non esiste un registro delle modifiche.** Le scritture seguono un ordine che protegge gli altri file: dopo un'interruzione può restare spazio occupato da nessuno, che si recupera con un controllo del disco.
- Mentre ci sono modifiche in sospeso il volume risulta non chiuso, e un altro sistema propone di controllarlo. Dopo `sync` risulta chiuso, a meno che un file rimosso sia ancora in uso.
- Un volume trovato non chiuso si può modificare, ma resta segnato così finché qualcuno non lo controlla.
- Un file o una cartella con una struttura danneggiata dà un errore; gli altri restano leggibili.
- Le date di FAT non hanno un fuso orario: valgono come se fossero UTC. Quelle di exFAT di solito lo indicano, e viene applicato.
- Con exFAT ogni elemento ha una somma di controllo: se è sbagliata, non compare nella cartella. I nomi oltre i 255 byte in UTF-8 si vedono accorciati, perché non ne esiste uno breve.
- La parte di un file exFAT mai scritta si legge come zero, anche se il disco contiene altro.

## NTFS

È il formato dei dischi preparati con Windows. I motivi delle scelte sono nella [decisione 0122](../decisions/0122-ntfs.md).

- Solo lettura: ogni modifica dà un errore.
- Legge anche i file compressi da Windows, quelli divisi in molte parti e quelli con parti mai scritte.
- Maiuscole e minuscole non contano, secondo la tabella conservata nel volume stesso. Se due nomi sono diversi solo per questo, vale quello identico.
- Gli elementi interni del formato, come `$MFT`, non si vedono.
- I file cifrati con EFS si vedono ma non si aprono. Lo stesso vale per collegamenti, file di OneDrive e file compressi con CompactOS o deduplicati.
- I nomi oltre i 255 byte in UTF-8 si vedono accorciati.
- Un volume che Windows non ha chiuso, per esempio con l'avvio rapido, si legge senza le modifiche rimaste nel registro.
- All'apertura si contano i blocchi liberi: con dischi molto grandi può richiedere un secondo o più.

## Prove

Su Linux, con dischi in memoria. `e2fsck`, lo strumento ufficiale di ext4, controlla ogni risultato: una libreria che verifica solo sé stessa non dimostra la compatibilità.

- Operazioni ed errori, su filesystem creati da Linux e da NOVA.
- Cartelle con 900 file, elencate anche a pezzi.
- Disco pieno, protetto, guasto, troppo piccolo o con altro contenuto.
- 150 dischi danneggiati a caso: possono dare errori, non interrompere il programma.
- 60 dischi con otto interruzioni ciascuno, mentre si creano, spostano ed eliminano cartelle, anche durante il ripristino precedente.
- 90 spegnimenti in punti casuali, anche con cartelle grandi e a disco pieno. Le scritture non ancora svuotate si perdono in parte e in qualsiasi ordine.
- Interruzioni in ogni momento della chiusura.

Per exFAT, `tools/nova-exfat-image` crea i volumi di prova, e `fsck.exfat` li controlla se il pacchetto `exfatprogs` è installato (provato con la versione 1.2.2). Si cambia poi un byte alla volta nelle strutture principali, e si provano valori impossibili con somme corrette.

Per NTFS il volume di prova è stato creato su Linux con `ntfs-3g` e si conserva già pronto in `tools/nova-ntfs-image`: ricrearlo richiede di montarlo, da amministratore. Con lo stesso strumento sono stati provati, una volta sola, volumi con 6.000 file in una cartella, blocchi da 512 byte a 64 KiB e settori fino a 4096 byte. Manca una prova con un volume scritto da Windows.

Le prove falliscono se si ignora l'ordine degli svuotamenti o se si toglie una delle correzioni a `rsext4`.

## Cache

`rsext4` conserva in memoria, per ogni filesystem, blocchi, file e mappe usati di recente. Le modifiche passano dal registro di ext4 e raggiungono il disco al più tardi con `sync`.

Lo spazio di ciò che si elimina risulta subito libero, ma si riusa solo quando l'eliminazione è permanente. Se manca, il filesystem conclude le modifiche e riprova da solo.

## Limiti attuali

- ext4 controlla le proprie strutture, non il contenuto dei file. Snapshot e compressione mancano.
- Collegamenti simbolici e file speciali compaiono negli elenchi, ma non si possono usare.
- Ogni lettura aggiorna la data di accesso, quindi causa anche scritture.
- Un'operazione alla volta per filesystem.
- Un filesystem danneggiato si [controlla e ripara](controllo-ext4.md) solo se si può fare senza eliminare nulla. Altrimenti serve `e2fsck` su Linux.
- Prove solo su dischi simulati, mai su hardware reale.
