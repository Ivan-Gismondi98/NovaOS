# Programmi per Linux provati

Programmi di Ubuntu 24.04, copiati senza modifiche in un [pacchetto](../apps/pacchetti.md#applicazioni-per-linux) di prova. Ognuno deve dare lo stesso risultato che dà su Ubuntu. Le prove sono semplici: dimostrano che il programma si avvia e svolge il compito indicato, non che funzioni ogni sua opzione.

| Pacchetto di Ubuntu | Versione | Programmi | Compito provato | Esito |
|---|---|---|---|---|
| bash | 5.2.21 | `bash` | Calcoli, elenchi, funzioni, flussi, processi in secondo piano; comandi da un terminale, sospesi e ripresi | Riuscito |
| dash | 0.5.12 | `dash` | Script con cicli, funzioni e segnali | Riuscito |
| mawk | 1.3.4 | `awk` | Somma di una colonna | Riuscito |
| sed | 4.9 | `sed` | Sostituzioni | Riuscito |
| grep | 3.11 | `grep` | Espressioni regolari | Riuscito |
| coreutils | 9.4 | `base64`, `basename`, `cat`, `chmod`, `cp`, `cut`, `date`, `dirname`, `du`, `env`, `expr`, `head`, `ls`, `md5sum`, `mkdir`, `mktemp`, `mv`, `od`, `realpath`, `rm`, `rmdir`, `seq`, `sha256sum`, `sleep`, `sort`, `split`, `stat`, `tail`, `tee`, `touch`, `tr`, `uname`, `uniq`, `wc`, `yes` | Un uso comune di ciascuno | Riuscito |
| diffutils | 3.10 | `cmp`, `diff` | File uguali e diversi | Riuscito |
| findutils | 4.9.0 | `find`, `xargs` | Ricerca per nome e comando sui risultati | Riuscito |
| gzip | 1.12 | `gzip` | Compressione e ritorno | Riuscito |
| bzip2 | 1.0.8 | `bzip2` | Compressione e ritorno | Riuscito |
| xz-utils | 5.4.5 | `xz` | Compressione e ritorno | Riuscito |
| tar | 1.35 | `tar` | Archivio compresso ed estratto | Riuscito |
| perl-base | 5.38.2 | `perl` | Un'espressione con elenchi | Riuscito |
| less | 590 | `less` | File più lungo dello schermo, fino alla fine | Riuscito |
| nano | 7.2 | `nano` | Nuovo file scritto e salvato | Riuscito |
| git | 2.43.0 | `git` | Nuovo archivio, aggiunta, salvataggio e storia | Riuscito |
| python3.12 | 3.12.3 | `python3.12` | JSON e server HTTP della libreria standard; un archivio SQLite modificato da tre processi insieme | Riuscito |
| util-linux | 2.39.3 | `flock` | Un file occupato da un altro programma, e poi libero | Riuscito |
| curl | 8.5.0 | `curl` | Pagina scaricata da `python3.12`, senza TLS | Riuscito |
| alsa-utils | 1.2.9 | `aplay`, `arecord` | [Suono e microfono](programmi-linux.md#suono) senza configurazione, scenario `linux-audio` | Riuscito |
| pulseaudio-utils | 16.1 | `pactl`, `paplay`, `parecord` | [PulseAudio](programmi-linux.md#pulseaudio) senza configurazione: descrizione del servizio, 24 bit riprodotti e 16 registrati, senza perdere campioni | Riuscito, provato a mano |
| mpg123 | 1.32.5 | `mpg123` | Un file MP3, con `-o oss` | Riuscito, provato a mano |
| l3afpad | 0.8.18 | `l3afpad`, editor con GTK 3 | Testo scritto e salvato, menu, chiusura | Riuscito, provato a mano |
| galculator | 2.1.4 | `galculator`, calcolatrice con GTK 3 | Un conto dalla tastiera | Riuscito, provato a mano |
| featherpad | 1.4.1 | `featherpad`, editor con Qt 5 | Testo scritto | Riuscito, provato a mano |

La libreria C è `glibc` 2.39. I programmi Rust di prova usano anche `musl`.

## Che cosa non funziona

| Programmi | Motivo |
|---|---|
| Con finestre che usano solo X11, OpenGL o Vulkan | C'è solo [Wayland](programmi-linux.md#finestre), senza accelerazione |
| Che dipendono da permessi e proprietari dei file | `chmod` riesce senza effetto, e i valori letti sono fittizi |
| Che creano collegamenti, come `ln` | I volumi non li offrono |
| Demoni che copiano sé stessi per ogni connessione | Le prese restano a un solo processo |
| Che modificano un file tramite la memoria, come alcuni database | `mmap` condiviso in scrittura non disponibile |
| `sox -t oss` | Si interrompe con lo stesso errore anche su Ubuntu |
| Contenitori, driver, `strace` e `gdb` | Richiedono il kernel Linux |

## Ripetere le prove

```sh
cargo nova run --scenario linux-comandi --timeout 120
cargo nova run --scenario linux-strumenti --timeout 120
cargo nova run --scenario linux-terminale --timeout 120
```

Le versioni sono quelle installate sul computer che esegue le prove. Gli script sono in `tools/nova-dev/src/linux/`, e si possono eseguire anche su Ubuntu.
