# Build e test

Questa pagina descrive i comandi di sviluppo disponibili oggi. Il workspace contiene questi crate:

- `kernel/nova-kernel`: kernel minimo, che gestisce le eccezioni, controlla i dati di avvio, prende il controllo di memoria, interrupt, timer e processori, esegue thread propri e programmi isolati e scrive sulla seriale;
- `kernel/nova-boot-screen`: immagine mostrata durante l'avvio;
- `kernel/nova-hal`: accesso all'hardware, separato per architettura;
- `kernel/nova-acpi`: lettura delle tabelle del firmware;
- `kernel/nova-scheduler`: regole dello scheduler;
- `kernel/nova-time`: calcoli dell'orologio e coda dei timer;
- `kernel/nova-memory`: scelta delle pagine fisiche e degli indirizzi virtuali;
- `kernel/nova-speculation`: controlli validi anche durante l'[esecuzione speculativa](../kernel/esecuzione-speculativa.md);
- `kernel/nova-capability`: handle, diritti e revoca;
- `kernel/nova-elf`: lettura e controllo dei programmi;
- `kernel/nova-abi`: numeri ed errori delle chiamate al kernel;
- `userland/nova-rt`: libreria di base dei programmi;
- `drivers/nova-block-client`: accesso ai dischi per i programmi;
- `drivers/nova-disk-server`: parte comune dei [driver dei dischi](../drivers/dischi.md);
- `drivers/nova-ethernet`, `drivers/nova-ethernet-port`, `drivers/nova-intel-ethernet` e `drivers/nova-ethernet-driver`: [schede di rete](../drivers/schede-di-rete.md);
- `drivers/nova-sound`, `drivers/nova-sound-port`, `drivers/nova-hda`, `drivers/nova-sound-server` e `drivers/nova-sound-driver`: [schede audio](../drivers/schede-audio.md);
- `drivers/nova-input`, `drivers/nova-evdev`, `drivers/nova-input-client`, `drivers/nova-input-server` e `drivers/nova-input-driver`: [tastiere, mouse e schermi tattili](../drivers/input.md);
- `drivers/nova-xhci`, `drivers/nova-usb`, `drivers/nova-hid`, `drivers/nova-usb-storage`, `drivers/nova-usb-audio` e `drivers/nova-usb-driver`: [USB](../drivers/usb.md);
- `drivers/nova-gpu-manager`: [scelta della scheda grafica](../drivers/schermi.md#scelta-della-scheda);
- `drivers/nova-screen`, `drivers/nova-screen-client`, `drivers/nova-screen-server`, `drivers/nova-screen-driver` e `drivers/nova-boot-screen-driver`: [schermi](../drivers/schermi.md);
- `audio/nova-audio-protocol`, `audio/nova-audio-core`, `audio/nova-audio-client` e `audio/nova-audio-service`: [servizio audio](../audio/servizio-audio.md);
- `audio/nova-system-sounds`, `audio/nova-system-sounds-client` e `audio/nova-sound-manager`: [suoni di sistema](../audio/suoni-di-sistema.md);
- `display/nova-display-protocol`: [protocollo delle finestre](../display/finestre.md);
- `network/nova-net-stack` e `network/nova-net-simulator`: [protocolli di rete](../network/protocolli.md) e rete simulata per le prove;
- `network/nova-encrypted-names`: [nomi cifrati](../network/servizio-di-rete.md#nomi-cifrati);
- `network/nova-net-protocol`, `network/nova-net-client` e `network/nova-network-service`: [servizio di rete](../network/servizio-di-rete.md);
- `drivers/nova-radio`, `drivers/nova-simulated-radio`, `drivers/nova-realtek-wifi`, `drivers/nova-wireless-driver`, `network/nova-wifi`, `network/nova-wifi-protocol`, `network/nova-wifi-client`, `network/nova-wifi-service` e `network/nova-wifi-router`: [Wi-Fi](../network/wifi.md), con la scheda simulata, il driver Realtek e il router Linux della prova;
- `storage/nova-external-disks`: [dischi esterni](../storage/dischi-esterni.md) per i programmi;
- `storage/nova-volume-manager`: trova le partizioni e avvia i servizi dei file;
- `userland/nova-program`: ciò che un programma riceve da chi lo avvia e accesso ai file;
- `userland/nova-test-program`: programma che tenta di violare l'isolamento;
- `userland/nova-std-test`: programma di prova della [libreria standard](libreria-standard.md);
- `userland/nova-session`: sessione provvisoria, letta dal disco;
- `userland/nova-identity-test`, `userland/nova-permissions-test` e `userland/nova-packages-test`: accesso, sessioni e applicazione di prova;
- `applications/`: manifesto, formato, servizio e client dei [pacchetti](../apps/pacchetti.md), [archivi](../apps/archivi.md) e [gestore delle applicazioni](../apps/gestore-delle-applicazioni.md);
- `compat/nova-linux-abi`, `compat/nova-linux-runtime` e `compat/nova-linux-test`: [programmi per Linux](../compat/programmi-linux.md) e programma di prova;
- `browser/nova-engine-protocol`, `browser/nova-engine-client`, `browser/nova-engine-test` e `browser/nova-fake-engine`: [motore di NOVA Browser](../browser/motore.md) e prove. `browser/nova-browser`: la sua [finestra](../browser/nova-browser.md). `browser/nova-web-shield`: le regole di [Web Shield](../browser/nova-browser.md#web-shield). `browser/nova-engine`, con Servo, `browser/nova-media`, che legge audio e video, e `browser/nova-wasm`, che esegue i programmi WebAssembly delle pagine, si compilano a parte. Le loro prove non sono in `cargo nova check`: `cargo test` nella cartella della seconda, circa mezzo minuto; per la terza `cargo test --release -p nova-wasm -p nova-engine --test prova` in `browser/nova-engine`, dopo `cargo nova engine`;
- `userland/nova-launcher`: avvio delle applicazioni isolate;
- `services/nova-system`: [programma iniziale](../services/avvio-del-sistema.md);
- `services/nova-service-manager`: gestore dei servizi;
- `services/nova-time-zone`: [fuso orario](../apps/impostazioni.md#data-e-ora) e ora legale;
- `services/nova-supervision` e `services/nova-service-registry`: suo protocollo, stati dei servizi e regole di riavvio;
- `services/nova-service-declaration` e `services/nova-service`: dichiarazione di un servizio sul disco e base comune dei programmi;
- `services/nova-audit-log` e `services/nova-audit`: formato e programma del [registro delle operazioni](../services/registro-delle-operazioni.md);
- `services/nova-accounts`, `services/nova-identity-protocol`, `services/nova-identity` e `services/nova-identity-client`: [utenti e accesso](../services/identita.md);
- `services/nova-permissions`, `services/nova-permission-engine` e `services/nova-permissions-client`: [permessi delle applicazioni](../services/permessi.md);
- `services/nova-secrets`, `services/nova-secrets-protocol`, `services/nova-secrets-service` e `services/nova-secrets-client`: [segreti degli utenti](../services/segreti.md);
- `services/nova-clock-protocol`, `services/nova-clock-service`, `services/nova-clock-client`, `services/nova-network-time` e `network/nova-nts`: [data e ora del computer](../services/orologio.md), anche dalla rete;
- `services/nova-screen-reader`: [lettore dello schermo](../design/componenti.md#lettore-schermo), a cui si dà una voce;
- `voice/nova-voice`: [voce italiana](../decisions/0172-voce-italiana.md) del lettore, con un workspace proprio e licenza GPL-3.0-or-later;
- `voice/nova-natural-voice` e `voice/nova-voice-protocol`: [voce naturale](../decisions/0275-voce-naturale.md) e messaggi con cui `nova-voice` la usa. La prima ha un workspace proprio e richiede un processore con AVX2;
- `intelligence/nova-intelligence`, `intelligence/nova-intelligence-protocol` e `intelligence/nova-model-runner`: [intelligenza artificiale locale](../ai/ai-locale.md). L'ultimo ha un workspace proprio e richiede un processore con AVX2;
- `terminal/nova-brush`: [shell](../apps/shell.md), con un workspace proprio. `terminal/nova-line-editor`: la riga che si corregge. `terminal/nova-commands`: i comandi per i file;
- `services/nova-preferences`, `services/nova-preferences-service` e `services/nova-preferences-client`: [preferenze degli utenti](../services/preferenze.md);
- `storage/nova-vfs`, `storage/nova-filesystem`, `storage/nova-fat` e `storage/nova-ntfs`: interfaccia dei [filesystem](../storage/filesystem.md), ext4, FAT, exFAT e NTFS;
- `storage/nova-volume-name`: nome di un volume, letto senza aprirlo;
- `storage/nova-disk-format`: [preparazione dei dischi esterni](../storage/dischi-esterni.md#preparare-un-disco);
- `tools/nova-exfat-image`: volumi exFAT per le prove;
- `tools/nova-ntfs-image`: volume NTFS per le prove;
- `storage/nova-file-protocol`, `storage/nova-file-server` e `storage/nova-storage`: protocollo, regole e programma del servizio dei file;
- `storage/nova-partition`: tabelle delle partizioni;
- `storage/nova-backup`, `storage/nova-backup-agent` e `userland/nova-backup-test`: [copie di sicurezza](../storage/copie-di-sicurezza.md), copie automatiche e programmi di prova;
- `storage/nova-disk-repair` e `userland/nova-disk-repair-test`: [riparazione dei dischi esterni](../storage/riparazione-dischi.md) e programma di prova;
- `boot/nova-boot-protocol`: dati che il loader consegna al kernel e loro validazione;
- `boot/nova-system-image` e `services/nova-update-protocol`: immagini firmate del sistema e loro installazione;
- `services/nova-update-downloader`: ricerca e scaricamento delle nuove versioni;
- `services/nova-update-search` e `services/nova-update-search-control`: ricerca giornaliera e messaggi che la comandano;
- `boot/nova-loader` e `boot/nova-boot-loader`: [caricatore](../boot/protocollo-di-avvio.md#caricatore-in-prova) in Rust, ancora in prova, con le sue regole;
- `boot/nova-boot-slots` e `boot/nova-boot-selector`: scelta della [versione del sistema](../boot/versioni-del-sistema.md);
- `boot/nova-install-plan`: [piano di installazione](../boot/installazione.md);
- `boot/nova-installer`: installazione su un disco secondo il piano, anche interrotta;
- `boot/nova-recovery`: diagnosi e [riparazione](../boot/riparazione.md) di un disco che non si avvia;
- `applications/nova-passwords` e `applications/nova-password-archive`: [regole delle password](../decisions/0086-regole-delle-password.md) e archivio cifrato di [RustyVault](../apps/rustyvault.md);
- `services/nova-diagnostics`: [diagnostica locale](../services/diagnostica.md);
- `boot/nova-install-medium`: contenuto del [supporto di installazione](../boot/supporto.md);
- `boot/nova-uefi-app`: programma UEFI di prova della Fase 1, utile per verificare il firmware;
- `tools/nova-fuzz`: [prove con dati alterati](prove-con-dati-alterati.md);
- `tools/nova-dev`: strumento che esegue controlli, build, test, creazione dell'immagine e avvio della VM.

## Requisiti

| Strumento | Versione | Serve per |
|---|---|---|
| Rust | 1.100.1, fissata in `rust-toolchain.toml` | tutti i comandi |
| QEMU | verificato con 8.2.2 (Ubuntu 24.04) | `cargo nova run`, `scenarios`, `vm` |
| OVMF | verificato con 2024.02 (Ubuntu 24.04) | `cargo nova run`, `scenarios`, `vm` |
| mtools | verificato con 4.0.43 (Ubuntu 24.04) | prove di `nova-fat`; `cargo nova image`, `run`, `scenarios` |
| QEMU per ARM64 e firmware AAVMF | verificati con 8.2.2 e 2024.02 (Ubuntu 24.04) | scenari `arm64-*`, tralasciati con un messaggio se manca QEMU |
| gcc-aarch64-linux-gnu | verificato con 13.3.0 (Ubuntu 24.04), facoltativo | scenari `arm64-linux*`, che `scenarios` tralascia con un messaggio se manca |
| e2fsprogs | verificato con 1.47.0 (Ubuntu 24.04, già presente) | prove del filesystem in `cargo nova check` e `test`; scenari `file`, `volumi`, `disco-cifrato`, `installazione-cifrata`, `settori-grandi`, `sistema`, `identita`, `permessi`, `pacchetti`, `applicazioni`, `archivio`, `spegnimento`, `supporto`, `supporto-usb`, `recupero`, `riparazione`, `riparazione-esterna`, `installazione`, `installazione-nvme`, `installazione-sata`, `sistema-usb`, `sistema-usb2`, `versione-nuova`, `copie`, `versione-errata`, `aggiornamento`, `aggiornamento-rete`, `std`, `shell`, `shell-dal-vivo`, `appunti-condivisi`, `linux`, `linux-audio`, `linux-comandi`, `linux-dinamico`, `linux-pacchetti`, `linux-rete`, `linux-segnali`, `linux-shell`, `linux-strumenti`, `linux-terminale`, `linux-thread`, `motore`, `motore-isolato`, `due-schermi`, `grafica`, `finestre`, `finestre-firmware`, `interazione`, `interazione-usb`, `componenti`, `riservatezza`, `schermo-riserva` e `tempi-finestre` |
| dosfstools, ntfs-3g | verificati con 4.2 e 2022.10.3 (Ubuntu 24.04) | prove di `nova-volume-name` in `cargo nova check` e `test` |
| sbsigntool, python3-virt-firmware, openssl | verificati con 0.9.4, 24.1.1 e 3.0.13 (Ubuntu 24.04) | scenari `avvio-protetto` e `arm64-avvio-protetto`, con chiavi di prova create e poi eliminate |
| exfatprogs | verificato con 1.2.2 (Ubuntu 24.04), facoltativo | controllo dei volumi exFAT nelle prove |
| cryptsetup | verificato con 2.7.0 (Ubuntu 24.04), facoltativo | confronto dei volumi cifrati nelle prove di `nova-encrypted-volume` |
| curl, tar, gzip, sha256sum | quelli di Ubuntu 24.04 | download e verifica di Limine |

Con `rustup` installato, `rustup toolchain install` eseguito nella cartella del repository scarica la versione di Rust corretta, con rustfmt, clippy, i target del kernel e di UEFI e i sorgenti della libreria standard usati da rust-analyzer.

## Comandi

| Comando | Effetto |
|---|---|
| `cargo nova check` | Formattazione, clippy e test, con gli stessi comandi della CI. Della grafica controlla formattazione e clippy: le sue prove si eseguono a parte |
| `cargo nova build` | Compila strumento, librerie, kernel e programma UEFI |
| `cargo nova test` | Esegue i test che girano su Linux |
| `cargo nova image` | Crea l'immagine di uno scenario in `target/nova/` |
| `cargo nova run` | Crea l'immagine del kernel, la avvia in QEMU e controlla il risultato |
| `cargo nova scenarios` | Esegue tutti gli scenari di prova, in parallelo, senza usare più processori virtuali di quelli reali |
| `cargo nova desktop` | Apre NOVA OS in una finestra, [per usarlo](#usare-nova-os) |
| `cargo nova usb` | Crea il file di una [chiavetta avviabile](../boot/avvio-da-chiavetta.md#creare-la-chiavetta) con NOVA OS |
| `cargo nova vm` | Verifica che QEMU avvii il solo firmware UEFI |
| `cargo nova engine` | Compila Servo e prepara il [pacchetto](../browser/motore.md#preparare-il-pacchetto) di NOVA Browser |
| `cargo nova craft` | Prepara il pacchetto di una delle [applicazioni di ArtCraft](../apps/artcraft.md), di [NotepadRR](../apps/notepadrr.md), di [RSCode](../apps/rscode.md), di [VSCodium](../apps/vscodium.md) o di [Brave](../apps/brave.md) |
| `cargo nova claude-code` | Prepara il pacchetto di [Claude Code](../apps/claude-code.md) per questo computer |
| `cargo nova model` | Scarica un [modello linguistico](../ai/ai-locale.md#provare-un-modello-vero), 1,1 GB, e ne prepara il pacchetto per questo computer |
| `cargo nova fuzz` | Cerca errori con [dati alterati](prove-con-dati-alterati.md), su Linux |
| `cargo nova dependencies` | Controlla [vulnerabilità note, licenze e provenienza](../decisions/0167-controllo-delle-librerie.md) delle librerie esterne. Richiede la rete e `cargo-deny` |
| `cargo nova debug` | Avvia uno scenario fermo, in attesa di [GDB](#debug-del-kernel-con-gdb) |
| `cargo nova fingerprints` | Compila il sistema e scrive le [impronte dei suoi file](#versioni-riproducibili) |
| `cargo nova progress` | Ricalcola la statistica del README dalle voci di [Avanzamento](../avanzamento.md) |
| `cargo nova help` | Mostra comandi e opzioni |

Prima di aprire una pull request è sufficiente `cargo nova check`. Per correggere la formattazione: `cargo fmt --all`.

I comandi terminano con codice 0 se tutto è riuscito, 1 se un controllo fallisce e 2 se gli argomenti non sono validi.

I comandi Cargo generici, come `cargo build --workspace`, non funzionano sull'intero workspace: il kernel si compila per `x86_64-unknown-none` e, [in parte](../kernel/arm64.md), per `aarch64-unknown-none-softfloat`, i programmi UEFI per `x86_64-unknown-uefi` e, in parte, `aarch64-unknown-uefi`. `cargo nova` usa per ogni crate il target corretto.

## Avvio di NOVA OS in QEMU

`cargo nova run` ripete tutta la catena senza interventi manuali:

1. compila per x86-64 il kernel, il programma di prova e il gestore dei servizi;
2. scarica Limine, se non è già in `target/nova/`, e ne controlla l'impronta SHA-256. Con `--nova-loader` usa invece il [caricatore in prova](../boot/protocollo-di-avvio.md#caricatore-in-prova), come `cargo nova scenarios`;
3. crea un volume FAT32 da 64 MiB con loader, configurazione e kernel;
4. avvia QEMU con OVMF e con l'immagine in sola lettura, senza finestra né rete;
5. attende che il kernel chiuda QEMU, poi controlla codice di uscita e messaggi sulla seriale.

Sulla seriale compaiono, tra gli altri:

```text
NOVA OS 0.0.0: kernel avviato
Processore: AuthenticAMD, QEMU Virtual CPU version 2.5+
Memoria: 34 aree, 211224 KiB liberi
Framebuffer: assente
ACPI: revisione 2
Moduli: 0
Tabelle di pagina attive: 254636 KiB liberi, 45956 KiB recuperati dal loader
Protezioni: dati non eseguibili, SMEP assente, SMAP assente
Esecuzione speculativa: tabelle separate non necessarie, salti NON PROTETTI, [...]
Interrupt attivi: contatore ACPI a 24 bit, timer a 62568 kHz
Processori: 1, in uso 1
NOVA OS: prova completata
```

I numeri della memoria possono cambiare. Se la macchina non termina entro 60 secondi, il comando fallisce. Il log completo resta accanto all'immagine, per esempio in `target/nova/nova-avvio.log`, anche in caso di errore.

### Usare NOVA OS

`cargo nova desktop` avvia il sistema vero, senza prove: schermata di accesso, scrivania, RustyFiles e RustySettings. Al primo avvio si crea il proprio utente. Se il [pacchetto](../browser/motore.md#preparare-il-pacchetto) di NOVA Browser è pronto quando si crea il disco, c'è anche il browser, senza l'autorità di prova: apre solo i siti con un certificato vero. Le applicazioni preparate con `cargo nova craft`, `cargo nova claude-code` e `cargo nova model` si installano da [RustyStore](../apps/rustystore.md#applicazioni-preparate-su-questo-computer). Si chiude con Spegni, dal menu dell'utente. La macchina ha 15 GiB di memoria, che occupa man mano che servono. Se il computer, o Ubuntu in WSL, ne ha meno di 23, ne riceve 8 in meno di quelli presenti, e comunque almeno 4.

| Opzione | Effetto |
|---|---|
| nessuna | Riprende dal disco della volta precedente, in `target/nova/nova-desktop-vero.disco` |
| `--update` | Porta in quel disco i programmi del sistema appena compilati. Utenti, file, scelte e applicazioni scaricate restano. Il disco di prima si conserva accanto, in `disco0.prima`, fino alla volta successiva |
| `--new` | Cancella quel disco e ricomincia |
| `--usb` | Parte da una [chiavetta simulata](../boot/avvio-da-chiavetta.md), con un disco tutto suo |
| `--kvm` | Usa il processore del computer: molto più veloce, vedere [Con il processore reale](#con-il-processore-reale) |
| `--display <nome>` | Schermo di QEMU, da `qemu-system-x86_64 -display help`. Quello predefinito è `gtk`, che si apre a 1280x800; la finestra si può allargare. Con `sdl` i clic possono finire altrove, vedere sotto |

La finestra richiede il pacchetto `qemu-system-gui` di Ubuntu. Con WSL2 si apre sul desktop di Windows. La rete è quella simulata da QEMU, senza accessi dall'esterno, e i suoni passano da PulseAudio o PipeWire, se rispondono. In WSL2 se ne occupa Windows, con la presa indicata da `PULSE_SERVER`. Se non risponde nessuno, il sistema si apre in silenzio e un messaggio lo dice.

Windows tiene per sé molte combinazioni con il tasto Windows, che in NOVA OS è Sistema. La ricerca si apre anche con Ctrl+Alt+R, e le altre scorciatoie si cambiano nella pagina [Tastiera](../design/NOVA_INTERACTION_SETTINGS.md#scorciatoie).

Con `sdl` QEMU chiude il mouse nella finestra. In WSL2, dopo averla ingrandita, il puntatore resta nell'area di prima: la freccia è in un punto e NOVA OS riceve il clic in un altro. È successo il 28 dicembre 2026 su un computer Windows, e si ripete su Linux con Weston e Xwayland. `gtk` non chiude il mouse. La sua finestra partirebbe da 640x480: `cargo nova desktop` le dà un tema con una dimensione minima di 1280x800, valido solo per quella finestra.

#### Copiare e incollare con Windows

In WSL2 un testo copiato o tagliato in NOVA OS si incolla in Windows, e viceversa. Vince sempre l'ultimo copiato.

- Passa solo testo, fino a 1 MiB.
- Windows riceve subito ciò che si copia in NOVA OS. NOVA OS legge gli appunti di Windows solo quando ci si incolla qualcosa.
- Le password copiate da RustyVault non escono.
- Se ne occupa un PowerShell che si apre e si chiude con la finestra. Se si ferma prima, alla copia successiva ne parte un altro, e un messaggio lo dice. Fuori da WSL gli appunti restano separati, e un messaggio lo dice.

La parte su Windows si prova in WSL con `cargo test -p nova-dev host_text -- --ignored`: usa gli appunti veri, e alla fine rimette il testo che c'era.

### Scenari

| Scenario | Che cosa verifica |
|---|---|
| `avvio` | Il kernel parte con la sola seriale e accetta i dati di avvio |
| `dati` | Il kernel riceve anche un modulo, di cui controlla il contenuto, la data e uno schermo, su cui mostra il logo e rilegge ogni pixel |
| `interruzione` | Dopo un punto di interruzione l'esecuzione riprende |
| `panic` | Un panic indica file, riga e motivo |
| `divisione`, `istruzione`, `indirizzo`, `pagina` | Divisione per zero, istruzione non valida, indirizzo non rappresentabile e memoria assente producono il messaggio corretto |
| `scrittura`, `esecuzione` | Il codice non si può modificare e i dati non si possono eseguire |
| `stack` | L'esaurimento dello stack viene segnalato, senza riavvii |
| `memoria` | Pagine fisiche, blocchi virtuali e heap: nessuna pagina doppia, persa o alterata |
| `liberata`, `guardia` | Una pagina restituita e quella che precede un blocco non sono accessibili |
| `mappa-codice`, `mappa-dati` | Dalla mappa diretta non si può modificare il codice né eseguire |
| `utente`, `utente-codice` | Il kernel non può leggere né eseguire pagine utente, con un processore simulato completo |
| `tempo` | Orologio, timer, lavoro rinviato e interrupt in attesa |
| `thread` | Creazione e fine dei thread, attese, suddivisione del tempo tra le classi |
| `computer` | Le dodici prove del menu della [chiavetta](../boot/avvio-da-chiavetta.md#prove-del-computer), una dopo l'altra, con due processori AMD |
| `processo` | Programmi con memoria propria: avvio, fine, limite di memoria, chiusura forzata |
| `isolamento` | Programmi ostili: ogni tentativo viene fermato e il resto continua |
| `difese`, `difese-thread`, `difese-messaggi`; gli stessi con `difese-amd` | [Difese dall'esecuzione speculativa](../kernel/esecuzione-speculativa.md) con processori Intel e AMD esposti: contenuto delle tabelle dei programmi, poi isolamento, thread e messaggi. QEMU avvisa che non simula alcuni comandi: è previsto |
| `costo` | Tempo di una chiamata e di una richiesta tra programmi, significativo solo su un processore reale |
| `thread-programmi` | Più thread nello stesso programma, coordinati e terminati insieme in ogni modo possibile |
| `chiamate` | [Chiamate a caso](prove-con-dati-alterati.md#chiamate-al-kernel) da molti programmi insieme, anche con un dispositivo: il kernel le regge e riprende tutta la memoria |
| `quote` | [Limiti](../kernel/processi.md#limiti) di thread e di tempo di programmi che ne avviano altri |
| `messaggi` | Handle, eventi, canali e flussi tra programmi, anche errati, lenti o interrotti |
| `condivisa` | Memoria condivisa tra programmi, diritti, richieste errate e usi vietati |
| `servizi` | Programmi avviati da altri programmi, anche creati da un file, [gestore dei servizi](../services/gestore-dei-servizi.md) con dipendenze, avvio su richiesta e servizi difettosi |
| `dispositivi` | Un programma usa un dispositivo virtuale, lo abbandona a metà e un altro lo riprende |
| `driver` | Il gestore dei dispositivi sceglie i driver, li controlla e sostituisce quelli interrotti o bloccati, con l'isolamento attivo |
| `iommu` | Un dispositivo non raggiunge la memoria altrui; poi le stesse prove di `dispositivi` |
| `iommu-amd` | Le stesse regole con l'unità dei computer AMD, su un solo dispositivo |
| `iommu-riservata` | Aree di memoria che il firmware riserva alla scheda grafica |
| `disco` | Settori letti, scritti e conservati da un disco virtuale, anche con errori e in sola lettura. Al termine se ne controlla il contenuto |
| `disco-nvme` | Le stesse prove con un [disco NVMe](../drivers/dischi.md#dischi-nvme) simulato |
| `disco-sata` | Le stesse prove con due [dischi SATA](../drivers/dischi.md#dischi-sata) dello stesso controller, simulati |
| `rete` | Pacchetti scambiati con un router simulato da QEMU, anche in eccesso e con client difettosi; indirizzo automatico e connessioni TCP, dirette e tramite il servizio di rete, che viene interrotto e sostituito. Senza contatti con la rete del computer |
| `rete-intel`, `rete-intel-server`, `rete-realtek` | Come sopra, con le schede Intel 82574L e 82576 e Realtek 8139C+ simulate da QEMU |
| `audio` | Suono riprodotto e registrato per intero con due [schede audio](../drivers/schede-audio.md) virtuali, che usano file al posto di quelle del computer; [servizio audio](../audio/servizio-audio.md) con più programmi, volumi e permessi |
| `audio-hda` | Come sopra, con due schede Intel HDA simulate da QEMU |
| `audio-usb` | Cuffie USB collegate, scelte e tolte mentre un programma suona. Ogni brano deve uscire dal dispositivo previsto |
| `schede-a-caldo` | Una scheda audio, una di rete, un disco NVMe e un controller USB [collegati e tolti](../kernel/dispositivi.md#collegamento-a-computer-acceso) mentre il sistema è acceso, [fermi](../drivers/autorizzazione-delle-schede.md) fino all'autorizzazione di un amministratore, poi usati con suono, mouse, tastiera, file sul disco e su una chiavetta, e una connessione che riprende |
| `schede-ricordate` | Schede [autorizzate per sempre](../drivers/autorizzazione-delle-schede.md#ricordare-una-scheda), riconosciute all'avvio e quando si ricollegano, poi revocate; un disco viene revocato mentre un programma vi scrive |
| `schede-non-isolate` | Una scheda che nessuno può autorizzare, perché il computer non ne limita la memoria |
| `schermo` | Immagini, zone e puntatore su due [schermi](../drivers/schermi.md) virtuali, riletti punto per punto mentre la macchina è accesa |
| `input` | [Tastiera, mouse, tavoletta e schermo tattile](../drivers/input.md) virtuali, azionati da `cargo nova` mentre la macchina è accesa |
| `ps2` | [Tastiera e mouse PS/2](../drivers/input.md#tastiera-e-touchpad-ps2) del computer simulato, azionati da `cargo nova` |
| `sospensione-ps2` | Come `ps2`, dopo una [sospensione](../kernel/alimentazione.md) |
| `usb` | [Tastiera, mouse e tavoletta USB](../drivers/usb.md), collegati e tolti mentre la macchina è accesa |
| `copie` | [Copie di sicurezza automatiche](../storage/copie-di-sicurezza.md#copie-automatiche) su un disco USB, riaperte su Linux |
| `dischi-esterni` | [File di chiavette](../storage/dischi-esterni.md) preparate da altri sistemi, letti, modificati, preparati da capo e divisi in più volumi |
| `chiavetta` | [Dischi USB](../drivers/usb.md#dischi) collegati e tolti mentre la macchina è accesa, con errori e rallentamenti |
| `chiavetta-usb2` | Gli stessi dischi con il [controller USB dei computer meno recenti](../drivers/usb.md#computer-meno-recenti) |
| `usb1`, `chiavetta-usb1` | Le prove di `usb` e `chiavetta` con un controller USB 1.1 |
| `usb1-intel`, `chiavetta-usb1-intel` | Le stesse prove con il controller USB 1.1 dei computer Intel, i cui registri si raggiungono [con le porte](../kernel/dispositivi.md#registri-raggiunti-con-le-porte) |
| `schermo-avvio` | Le stesse immagini sullo schermo lasciato dal firmware, per le schede senza un driver proprio |
| `schermo-blocco` | [Messaggi del kernel sullo schermo](../kernel/hal.md#messaggi-sullo-schermo), poi il motivo di un blocco, letti da due immagini dello schermo di QEMU |
| `file` | File e cartelle di un disco creato da Linux, con permessi, interruzioni e disco che scompare. Al termine li controlla Linux |
| `volumi` | [Gestore dei volumi](../storage/volumi.md): partizioni aperte, chiuse, perse e ritrovate |
| `disco-cifrato` | [Volume cifrato](../storage/volumi-cifrati.md): frase, chiave di recupero, disco perso e ritrovato, blocco, velocità |
| `settori-grandi` | Le stesse operazioni su un disco NVMe con [settori da 4096 byte](../drivers/dischi.md#settori-da-4096-byte) |
| `sistema` | [Sistema completo](../services/avvio-del-sistema.md) con i servizi dichiarati sul disco e il [registro delle operazioni](../services/registro-delle-operazioni.md), che riparte dopo ogni interruzione |
| `identita` | [Utenti](../services/identita.md): accessi riusciti e rifiutati, sessioni, cartelle personali e amministrazione |
| `permessi` | [Applicazioni isolate](../services/permessi.md) con i soli permessi scelti dall'utente, e [segreti](../services/segreti.md) |
| `suoni-guasto` | Il servizio audio si interrompe durante un [suono di sistema](../audio/suoni-di-sistema.md), poi i suoni riprendono |
| `servizi-ritrovati` | Rete e audio si interrompono durante la sessione, che li [ritrova](../apps/gestore-delle-applicazioni.md#se-un-servizio-si-interrompe) per le applicazioni avviate dopo |
| `pacchetti` | [Applicazioni installate](../apps/pacchetti.md), aggiornate e rimosse da un amministratore; una per un altro processore è rifiutata |
| `applicazioni` | [Applicazioni firmate](../apps/gestore-delle-applicazioni.md) avviate e fermate per conto della scrivania |
| `caratteri` | [Pacchetti di caratteri](../apps/pacchetti.md#caratteri) alterati, incompleti o di altri rifiutati; quelli validi installati, prestati in sola lettura, aggiornati e rimossi |
| `scritture` | Una finestra con testi giapponesi, cinesi e coreani, scritti con i [caratteri installati](../apps/pacchetti.md#caratteri) e confrontati punto per punto con l'immagine attesa |
| `kit` | Cinque applicazioni e un servizio creati, provati, compilati e firmati senza rete con il solo [kit](kit-applicazioni.md), poi installati e usati con la tastiera: un contatore, riaperto, un registratore, senza e con il microfono, e un lettore di colori, che senza il permesso non legge lo schermo e con il permesso copia un testo negli appunti. La quarta fa domande al servizio, che parte con lei, resta uno solo con due finestre aperte e finisce dopo l'ultima. La quinta fa domande al modello locale, senza e con il permesso |
| `archivio` | Applicazioni e aggiornamenti scaricati da un [archivio](../apps/archivi.md) firmato |
| `installazione` | Avvio da un disco su cui NOVA OS è stato [installato](../boot/installazione.md) accanto a un altro sistema |
| `installazione-nvme` | Lo stesso avvio da un disco NVMe |
| `installazione-sata` | Lo stesso avvio da un disco SATA |
| `sistema-usb` | [Avvio da una chiavetta](../boot/avvio-da-chiavetta.md), tolta e ricollegata |
| `sistema-usb2` | Avvio da una chiavetta con il [controller USB dei computer meno recenti](../drivers/usb.md#computer-meno-recenti) |
| `portatile` | [Chiavetta](../boot/avvio-da-chiavetta.md#creare-la-chiavetta) con il sistema completo: primo utente, scrivania e spegnimento, in un computer con altri 24 dispositivi senza driver |
| `portatile-bios` | La stessa chiavetta in un computer senza firmware UEFI |
| `spegnimento` | [Spegnimento](../kernel/alimentazione.md) del computer alla chiusura del sistema |
| `riparazione` | Avvio da un disco danneggiato e poi [riparato](../boot/riparazione.md) |
| `vpn` | [VPN](../network/vpn-wireguard.md) con le conferme di un amministratore, un server che tace, l'orologio riportato indietro, servizi che si interrompono e controllo di ciò che passa sul cavo |
| `wifi` | [Wi-Fi](../network/wifi.md) con una scheda simulata e un router Linux in un'altra macchina virtuale: ricerca, password sbagliata, collegamento con WPA2 e WPA3, interruzione, passaggio al cavo, falsa chiusura, password conservate e rete nascosta. La prima volta scarica circa 150 MB |
| `riparazione-esterna` | [Riparazione](../storage/riparazione-dischi.md) di un disco USB danneggiato, con i dischi tolti durante il lavoro, e un volume ext4 [allungato](../storage/riparazione-dischi.md#allungare-un-volume) |
| `installazione-guidata` | [Installazione guidata](../boot/supporto.md#installazione-guidata) dal supporto, con mouse e tastiera, su un disco che contiene altro |
| `installazione-cifrata` | Installazione con i [documenti cifrati](../boot/supporto.md#documenti-cifrati), poi avvio dal disco: frase sbagliata, frase giusta e primo utente |
| `installazione-voce` | La stessa installazione con la sola tastiera, ascoltando il [lettore dello schermo](../boot/supporto.md#lettore-dello-schermo) da una scheda audio |
| `riparazione-guidata` | [Riparazione guidata](../boot/supporto.md#riparazione-guidata) dal supporto, con mouse e tastiera, di un disco che non si avvia più, dopo aver copiato i documenti su una chiavetta |
| `supporto-usb` | [Installazione da una chiavetta](../boot/supporto.md) su un disco vuoto |
| `supporto` | Il [supporto](../boot/supporto.md) installa NOVA OS su un disco vuoto, da cui il computer riparte |
| `supporto-bios`, `installazione-bios`, `recupero-bios` | Installazione, anche guidata, e riparazione in un computer [senza UEFI](../boot/supporto.md#computer-senza-uefi), con disco SATA e porte USB 2.0 |
| `recupero` | Il supporto ripara un disco che non si avvia più, da cui il computer riparte |
| `versione-nuova`, `versione-errata`, `versione-danneggiata`, `versione-fallita` | Avvio di prova di una nuova [versione del sistema](../boot/versioni-del-sistema.md), con conferma o ritorno alla precedente |
| `avvio-protetto` | [Avvio protetto](../boot/versioni-del-sistema.md#avvio-protetto): dieci dischi alterati rifiutati con Secure Boot, due per il volume del sistema, poi quello intatto che si avvia fino in fondo |
| `aggiornamento` | Installazione di una nuova versione firmata, riavvio e conferma |
| `aggiornamento-rete` | Ricerca, scaricamento e installazione di una nuova versione, riavvio e conferma |
| `grafica` | Interfaccia disegnata nei tre temi dal [prototipo](../../graphics/README.md): ogni schermata deve coincidere con quella di Linux e resta in `target/nova/nova-grafica/` |
| `finestre` | [Finestre](../display/finestre.md) di programmi separati nel sistema completo, anche con programmi difettosi: lo schermo deve coincidere con quello disegnato su Linux |
| `riservatezza` | Permessi per [appunti e immagini dello schermo](../display/finestre.md#appunti-e-immagini-dello-schermo), poi guasti di driver e servizio grafico: le finestre tornano e si possono usare |
| `due-schermi` | Finestre su due schermi con ingrandimenti diversi, scollegati, sostituiti e portati in 4K a computer acceso |
| `schermo-riserva` | Le stesse finestre quando la [scheda preferita](../drivers/schermi.md#scelta-della-scheda) si guasta e subentra quella di riserva |
| `tempi-finestre` | Tempi delle [finestre](../display/verifica-fase-12.md#tempi) in Full HD e in 4K, significativi solo con `--kvm` |
| `finestre-firmware` | Le stesse finestre su uno schermo preparato dal firmware, con il puntatore disegnato dal servizio |
| `interazione` | Le stesse [finestre](../display/finestre.md) usate con mouse, sola tastiera e schermo tattile: schermo, puntatore ed eventi ricevuti dai programmi |
| `componenti` | [Componenti](../design/componenti.md) di un'applicazione usati con mouse, sola tastiera e schermo tattile, uno per tema, e dopo un guasto del servizio grafico: la finestra deve coincidere con quella disegnata su Linux |
| `preferenze` | Due finestre, cornici e sfondo seguono le [preferenze](../services/preferenze.md) dell'utente, anche dopo un guasto del servizio, un riavvio improvviso e il cambio di utente |
| `scrivania` | Tre utenti usano [barra, dock e menu](../apps/scrivania.md) con mouse, tastiera e tocco; la scrivania si interrompe e riparte |
| `launcher` | [Launcher](../apps/scrivania.md#launcher), applicazioni preferite, riavvio e spegnimento veri della macchina virtuale |
| `ricerca` | [Ricerca](../apps/scrivania.md#ricerca) di applicazioni, impostazioni e comandi sopra a ogni finestra, con la conferma prima di uscire o spegnere |
| `ricerca-documenti` | [Documenti](../apps/scrivania.md#documenti) trovati per nome e aperti in RustyFiles o in RustyPhotos, e ricerca che continua in RustyFiles |
| `impostazioni` | [Impostazioni](../apps/impostazioni.md) con mouse e tastiera: le scelte valgono subito e restano sul disco |
| `impostazioni-rete` | [Pagina Rete](../apps/impostazioni.md#rete): un amministratore rende privata la rete e blocca un'applicazione, un altro utente non può cambiarlo |
| `impostazioni-vpn` | [Pagina VPN](../apps/impostazioni.md#vpn): una VPN aggiunta da un file, collegata, spenta dai Controlli rapidi ed eliminata |
| `impostazioni-wifi` | [Pagina Wi-Fi](../apps/impostazioni.md#wi-fi): password sbagliata e giusta, rete lasciata e ritrovata dai Controlli rapidi, un altro utente che non vede le reti conservate |
| `impostazioni-applicazioni` | [Applicazioni da un file](../apps/impostazioni.md#installare-applicazioni): file alterati rifiutati, una installata, aperta e aggiornata, una rimossa |
| `intelligenza` | [Intelligenza artificiale locale](../ai/ai-locale.md) accesa dalle Impostazioni: un modello minuscolo rinuncia a file, rete e programmi, risponde con e senza il permesso di leggere documenti e domande precedenti, le dimentica, e lascia la memoria quando si spegne |
| `assistente` | [NOVA Assistant](../apps/nova-assistant.md): comandi ad AI spenta, ricerca di un documento, accensione dalle Impostazioni, una domanda con i documenti permessi, e lo spegnimento che vale subito nella finestra già aperta |
| `riordino` | Una cartella riordinata da [NOVA Assistant](../apps/nova-assistant.md) e RustyFiles: un elenco rifiutato, un riordino confermato e annullato, uno che resta, con i file e il registro controllati sul disco |
| `impostazioni-schede` | [Pagina Schede collegate](../apps/impostazioni.md#schede-collegate): una scheda di rete e un disco collegati a computer acceso, autorizzati, ricordati e revocati |
| `impostazioni-ricerca` | Domanda sulla [ricerca giornaliera](../apps/impostazioni.md#dalla-rete), avviso, scaricamento da un server fuori dalla rete locale, riavvio e conferma |
| `impostazioni-aggiornamenti` | [Pagina Aggiornamenti](../apps/impostazioni.md#aggiornamenti): file rifiutati, una nuova versione installata, il riavvio e la conferma |
| `impostazioni-copie` | [Pagina Copie di sicurezza](../apps/impostazioni.md#copie-di-sicurezza): disco scelto, chiave di recupero, documenti ripristinati |
| `impostazioni-suoni` | [Pagina Suoni](../apps/impostazioni.md#suoni) con mouse, tastiera e tocco, e i suoni ascoltati |
| `scelta-file` | [Un file scelto dall'utente](../decisions/0205-finestra-per-scegliere-un-file.md) sostituisce un suono, senza che le Impostazioni leggano i documenti |
| `suoni-scrivania` | [Suoni](../audio/suoni-di-sistema.md#eventi-della-scrivania-e-dei-file) di finestre, menu, volume, notifiche, copie e Cestino, confrontati con i file |
| `suoni-spenti` | Riavvio e spegnimento senza attese, con i suoni di avvio e spegnimento spenti o con il computer in silenzio |
| `rustyfiles` | [RustyFiles](../apps/rustyfiles.md) con documenti veri e una chiavetta: schede, copia, ricerca, archivi ZIP, annullamento e Cestino |
| `terminale` | [RustyTerminal](../apps/rustyterminal.md): `bash` di Ubuntu, copia e incolla, Ctrl+C, chiusura |
| `terminale-strumenti` | `git` e Python di Ubuntu in RustyTerminal: più memoria con [`memoria`](../apps/pacchetti.md), e la rete solo se concessa |
| `schermata` | [RustyShot](../apps/rustyshot.md): immagini dello schermo salvate, scartate e rilette dal disco |
| `rustydisks` | [RustyDisks](../apps/rustydisks.md): un disco USB danneggiato controllato, copiato e riparato da due utenti, il volume di un altro allungato, e uno nuovo creato, eliminato e creato di nuovo |
| `rustysecurity` | [RustySecurity](../apps/rustysecurity.md): protezioni, e registro delle operazioni aperto con la password e filtrato |
| `rustysecurity-protetto` | RustySecurity su un disco firmato, con Secure Boot attivo: l'avvio risulta protetto |
| `rustystore` | [RustyStore](../apps/rustystore.md): archivio aggiunto con indirizzo e chiave, applicazione installata con ciò che le serve, un'altra aggiornata |
| `rustyvault` | [RustyVault](../apps/rustyvault.md): archivio creato, chiuso e riaperto, una password copiata e incollata, il file aperto anche su Linux |
| `rustyvault-copia` | [RustyVault](../apps/rustyvault.md): archivio ripreso da una copia tra i documenti, dopo il rifiuto di una alterata e di una password sbagliata, e ritrovato riaprendo il programma |
| `rustyphotos` | [RustyPhotos](../apps/rustyphotos.md): immagini aperte da RustyFiles e dal dock, ingrandite, trascinate e ruotate |
| `monitor` | [RustyMonitor](../apps/rustymonitor.md): processore e memoria di ogni applicazione, e una che viene fermata |
| `consigli` | [RustyMonitor](../apps/rustymonitor.md#consigli) nota un'applicazione che lavora senza sosta, e l'utente la ferma |
| `scorciatoie` | [Scorciatoie](../design/NOVA_INTERACTION_SETTINGS.md#scorciatoie) cambiate e tolte da ogni utente nelle Impostazioni, tastiera spagnola e greca con il passaggio alle lettere latine, ebraica e araba con il testo da destra a sinistra |
| `fuso-orario` | Orologio e aspetto automatico secondo il [luogo](../apps/impostazioni.md#data-e-ora) scelto da ogni utente |
| `nomi-cifrati` | [Nomi cifrati](../network/servizio-di-rete.md#nomi-cifrati): server con il certificato di un altro, poi quello giusto, e nessun nome in chiaro sul cavo |
| `ora-di-rete` | [Data e ora dalla rete](../services/orologio.md#ora-dalla-rete): server assente, certificato sbagliato, risposta cambiata, salto assurdo e ora giusta |
| `ingrandimento` | [Tutto più grande](../decisions/0170-ingrandimento.md) sullo schermo, a scelta di ogni utente |
| `primo-avvio` | [Permessi chiesti](../apps/scrivania.md#permessi-al-primo-avvio) prima di avviare un'applicazione: rimandati, concessi, negati |
| `notifiche` | [Notifiche](../apps/scrivania.md#notifiche) con e senza permesso, avviso di un'interruzione, Non disturbare |
| `controlli` | [Controlli rapidi](../apps/scrivania.md#controlli-rapidi) con una scheda di rete e una audio: cavo scollegato, volume, Non disturbare |
| `gesti` | [Gesti scelti da ogni utente](../design/NOVA_INTERACTION_SETTINGS.md), provati con uno schermo tattile virtuale e riportati al profilo Standard da tastiera |
| `disposizione` | [Edit Mode](../design/NOVA_EDIT_MODE.md): dock spostato, ridimensionato e riordinato con mouse, tocco e tastiera; parti nascoste di barra e launcher |
| `anteprime` | [Anteprime delle finestre](../decisions/0255-anteprime-dal-dock.md) accanto al dock in basso e a sinistra, con una finestra ridotta a icona e una in un altro desktop, chiuse da lì o scelte con la tastiera |
| `dock` | [Dock in tre parti](../decisions/0265-dock-in-tre-parti.md), in basso e a sinistra: elenco delle applicazioni, finestre ridotte a icona, Cestino e [applicazioni trascinate](../decisions/0266-applicazioni-trascinate-nel-dock.md), cartelle e documenti [trascinati da RustyFiles](../decisions/0267-trascinare-dalle-finestre.md) |
| `schermo-intero` | Una finestra [a schermo intero](../decisions/0268-schermo-intero.md): barra e dock spariscono e tornano dal bordo, con mouse, dita e tastiera |
| `desktop` | [Desktop virtuali](../display/finestre.md#desktop-virtuali) aperti, chiusi e raggiunti con mouse e tastiera, con finestre spostate dall'uno all'altro, [panoramica](../display/finestre.md#panoramica) e [finestre affiancate](../display/finestre.md#finestre-affiancate) |
| `accesso` | [Schermata di accesso](../services/identita.md#schermata-di-accesso): primo utente, altri utenti e ospite, e [schermo bloccato](../display/finestre.md#schermo-bloccato) anche dopo due guasti |
| `lettore` | [Lettore dello schermo](../design/componenti.md#lettore-schermo) con la sola tastiera, testo al 200% e contrasto aumentato, anche a schermo bloccato. Una voce di prova scrive nel registro ciò che direbbe |
| `voce` | [Voce italiana](../decisions/0172-voce-italiana.md) del lettore, accesa prima dell'accesso e ascoltata da una scheda audio virtuale |
| `voce-naturale` | [Voce naturale](../decisions/0275-voce-naturale.md) del lettore, ascoltata da una scheda audio virtuale e confrontata con quella prodotta su Linux. L'emulazione impiega molto a prepararla: qui il lettore la attende, su un computer vero no |
| `voce-riserva` | Le stesse frasi di `voce`, dette da eSpeak NG perché la voce naturale non arriva in tempo |
| `inattivita` | Lo schermo si blocca dopo un minuto senza usare il computer, e la password mostra di nuovo la finestra. Dura circa 90 secondi |
| `interazione-usb` | Le stesse azioni con tastiera e mouse [USB](../drivers/usb.md), senza schermo tattile. La sessione legge anche una chiavetta |
| `std` | Un programma che usa solo la [libreria standard di Rust](libreria-standard.md), con file, thread, processi e accessi vietati; poi le [copie di sicurezza](../storage/copie-di-sicurezza.md), riaperte anche su Linux |
| `appunti-condivisi` | [Copia e incolla](#copiare-e-incollare-con-windows) tra RustyTerminal e il computer che ospita NOVA OS, simulato: nei due versi, con l'ultimo testo che vince, e senza risposta |
| `cronologia-appunti` | [Cronologia degli appunti](../apps/scrivania.md#cronologia-degli-appunti): due testi copiati dal terminale, il primo scelto dall'elenco e incollato; un altro utente trova l'elenco vuoto |
| `shell-dal-vivo` | [Shell di NOVA OS](../apps/shell.md) in RustyTerminal: permessi, correzione, cronologia, tastiera ai programmi, Ctrl+C, comandi per i file, applicazioni aperte per nome, file sul disco |
| `scritture-scrivania` | Un'applicazione con un nome giapponese e coreano nel Launcher, poi nomi di file e testi in quattro scritture in RustyTerminal, con le colonne allineate, e un [titolo di finestra](../decisions/0252-caratteri-cjk.md#titoli-delle-finestre) che cambia |
| `shell` | [brush](../apps/shell.md) esegue otto script, e i risultati devono essere gli stessi della `bash` di questo computer |
| `linux` | [Programmi per Linux](../compat/programmi-linux.md), con richieste errate e usi vietati, e un processo che rinuncia a file e rete e poi tenta di uscirne |
| `linux-comandi`, `linux-strumenti` | [Programmi di Ubuntu](../compat/programmi-provati.md), da `ls` a `git` e `python` |
| `linux-audio` | Un programma per Linux, `cat` e `aplay` [riproducono suoni](../compat/programmi-linux.md#suono), convertiti senza perdere campioni, anche con il protocollo di PulseAudio, e `arecord` registra dal microfono |
| `motore-isolato` | Il [motore di NOVA Browser](../browser/motore.md) non raggiunge file, rete e dispositivi, e i suoi guasti non fermano il programma |
| `motore` | Servo disegna pagine e risponde a clic, testo e rotellina. Richiede il pacchetto di `cargo nova engine --test`: `cargo nova scenarios` lo esegue solo se è pronto |
| `browser` | [NOVA Browser](../browser/nova-browser.md) con Servo: pagine, moduli, siti esclusi, dita e ingrandimento. Richiede lo stesso pacchetto |
| `browser-password` | Una [password di RustyVault](../decisions/0359-password-di-rustyvault-nel-browser.md) usata in una pagina di NOVA Browser: solo per il suo sito, senza che il browser legga l'archivio. Richiede lo stesso pacchetto |
| `browser-veri` | Quattro [siti di altri](../browser/nova-browser.md#a-ogni-prova), su Internet e con i loro certificati, visti in NOVA Browser come su Linux. Richiede lo stesso pacchetto e `HTTPS_PROXY`. **Si esegue solo per nome:** un sito può cambiare o non rispondere |
| `browser-video` | NOVA Browser riproduce un film consegnato a tratti dalla pagina e un video, con immagini e suono. Richiede lo stesso pacchetto |
| `browser-guasti` | NOVA Browser con un motore che si interrompe, si blocca o usa troppa memoria |
| `browser-cronologia` | NOVA Browser con pagine da ricordare: si cercano, restano cifrate dopo la chiusura, si eliminano, e un altro utente non le vede |
| `browser-nome-nascosto` | NOVA Browser [nasconde il nome](../network/connessioni-cifrate.md#nome-del-sito-nascosto) dei siti che lo permettono: la rete simulata lo cerca in ogni pacchetto |
| `browser-memoria` | NOVA Browser su un computer senza memoria sufficiente: non si apre, e lo spiega |
| `linux-dinamico` | Lo stesso programma, con le librerie dinamiche di Ubuntu |
| `linux-pacchetti` | [Applicazioni per Linux](../apps/pacchetti.md#applicazioni-per-linux) installate e avviate con i permessi |
| `linux-rete` | Programmi per Linux che usano la rete, i nomi e le attese su molte connessioni insieme |
| `linux-segnali` | Segnali ricevuti, attesi e inviati tra programmi per Linux e tra i loro thread |
| `linux-shell` | La shell e alcuni comandi di Ubuntu eseguono uno script |
| `wordcraft` | Il programma ufficiale [WordCraft](../apps/artcraft.md) si apre, riceve del testo, lo copia e lo incolla, e salva un documento, riletto poi su Linux. Serve prima `cargo nova craft wordcraft --test`, altrimenti si tralascia |
| `gridcraft`, `deckcraft`, `pdfcraft` | Altri tre programmi ufficiali di ArtCraft: un foglio con un calcolo e una presentazione, salvati dalla finestra di sistema e riletti su Linux; un PDF aperto. Serve prima `cargo nova craft <nome> --test` |
| `photocraft`, `vectorcraft`, `filmcraft`, `lightcraft`, `effectcraft`, `anicraft`, `designcraft`, `figcraft`, `texturecraft`, `materialcraft`, `soundcraft`, `cadcraft`, `stencilcraft`, `craft-anything` | Le altre applicazioni ufficiali di ArtCraft si aprono e si chiudono. Serve prima `cargo nova craft <nome> --test`, altrimenti lo scenario è tralasciato |
| `notepadrr` | Il programma ufficiale [NotepadRR](../apps/notepadrr.md) salva un testo con la finestra di sistema. Serve prima `cargo nova craft notepadrr --test`, altrimenti lo scenario è tralasciato |
| `rscode` | Il programma ufficiale [RSCode](../apps/rscode.md) apre una cartella, modifica un file e lo salva. Serve prima `cargo nova craft rscode --test`, altrimenti lo scenario è tralasciato |
| `codium-git` | VSCodium registra una modifica con Git e installa un'estensione da un file. Git, su Linux, rilegge poi dal disco le due versioni. Dura circa quindici minuti e serve lo stesso pacchetto |
| `codium` | Il programma ufficiale [VSCodium](../apps/vscodium.md) apre una cartella, modifica un file, lo salva e avvia una shell nel terminale interno. Dura circa dieci minuti. Serve prima `cargo nova craft codium --test`, altrimenti lo scenario è tralasciato |
| `brave` | Il programma ufficiale [Brave](../apps/brave.md) indica la propria protezione, apre un sito simulato, scarica un file e riproduce un film. Dura circa otto minuti. Serve prima `cargo nova craft brave --test`, altrimenti lo scenario è tralasciato |
| `claude-code` | Il programma ufficiale [Claude Code](../apps/claude-code.md) si apre in RustyTerminal, riceve del testo e chiede l'accesso. Serve prima `cargo nova claude-code`, altrimenti si tralascia |
| `trascinamento` | Un testo e un documento [trascinati tra un programma per Linux e RustyFiles](../display/finestre.md#da-una-finestra-allaltra): annullati, rifiutati e ricevuti |
| `linux-finestre` | Un programma per Linux con una [finestra propria](../compat/programmi-linux.md#finestre): testo, appunti, trascinamento, puntatore, tocco, menu, dimensioni e chiusura |
| `linux-terminale` | `bash`, `less` e `nano` di Ubuntu usati da un terminale: correzione della riga, Ctrl+C, Ctrl+Z, dimensione della finestra |
| `linux-thread` | Un programma per Linux con più thread, che usano insieme blocchi, file e altri programmi |
| `processori` | Quattro processori usano insieme heap, pagine e dati condivisi |
| `topologia` | Quattro thread si distribuiscono tra i core di due CPU con otto processori, e ogni processore riceve memoria vicina |
| `liberata-altro` | Un processore non raggiunge una pagina liberata da un altro |
| `arm64-avvio`, `arm64-dati` | Su [ARM64](../kernel/arm64.md) il kernel arriva al primo thread, con i dati di avvio convalidati, il modulo, la data e lo schermo |
| `arm64-interruzione`, `arm64-panic`, `arm64-istruzione`, `arm64-pagina`, `arm64-scrittura`, `arm64-esecuzione`, `arm64-stack` | Come gli scenari senza prefisso |
| `arm64-memoria`, `arm64-liberata`, `arm64-guardia`, `arm64-mappa-codice`, `arm64-mappa-dati`, `arm64-utente`, `arm64-utente-codice` | Come sopra, per le tabelle di pagina e le protezioni |
| `arm64-tempo`, `arm64-thread`, `arm64-processori` | Come sopra, con timer, due e quattro processori |
| `arm64-virtualizzazione` | Come `arm64-processori`, con il kernel al livello di eccezione 2 |
| `arm64-processo`, `arm64-isolamento`, `arm64-messaggi`, `arm64-thread-programmi`, `arm64-condivisa`, `arm64-quote`, `arm64-servizi` | Come gli scenari senza prefisso, con [programmi](../kernel/arm64.md#programmi) compilati per ARM64 |
| `arm64-dispositivi` | Come `dispositivi`, con gli interrupt che passano dal controller ITS |
| `arm64-iommu` | Come `iommu`, con l'unità SMMUv3 |
| `arm64-driver`, `arm64-disco`, `arm64-disco-nvme`, `arm64-file`, `arm64-volumi`, `arm64-rete`, `arm64-rete-intel`, `arm64-input`, `arm64-usb`, `arm64-chiavetta`, `arm64-dischi-esterni`, `arm64-schermo`, `arm64-audio`, `arm64-audio-hda` | Come gli scenari senza prefisso, con i [driver](../kernel/arm64.md#driver) compilati per ARM64 |
| `arm64-sistema`, `arm64-std`, `arm64-shell`, `arm64-identita`, `arm64-permessi`, `arm64-pacchetti`, `arm64-archivio`, `arm64-kit`, `arm64-copie`, `arm64-riparazione-esterna` | Come gli scenari senza prefisso, con il [sistema completo](../kernel/arm64.md#sistema-completo) |
| `arm64-grafica`, `arm64-finestre`, `arm64-interazione`, `arm64-accesso`, `arm64-desktop`, `arm64-launcher`, `arm64-impostazioni`, `arm64-impostazioni-rete`, `arm64-controlli`, `arm64-rustyfiles`, `arm64-rustystore`, `arm64-shell-dal-vivo`, `arm64-nomi-cifrati` | Come gli scenari senza prefisso, con finestre e desktop. `arm64-grafica` ammette pochi punti diversi di un'unità; senza sospensione, il menu dell'utente ha una voce in meno |
| `arm64-linux`, `arm64-linux-dinamico`, `arm64-linux-thread`, `arm64-linux-segnali`, `arm64-linux-rete`, `arm64-linux-shell`, `arm64-linux-terminale`, `arm64-linux-pacchetti` | Come gli scenari senza prefisso, con [programmi per Linux ARM64](../compat/programmi-linux.md#processori-arm64). Il primo avvio scarica pacchetti di Ubuntu |
| `arm64-installazione`, `arm64-installazione-nvme`, `arm64-installazione-guidata`, `arm64-supporto`, `arm64-sistema-usb`, `arm64-spegnimento`, `arm64-riparazione`, `arm64-recupero`, `arm64-versione-nuova`, `arm64-versione-errata`, `arm64-versione-fallita`, `arm64-aggiornamento`, `arm64-aggiornamento-rete`, `arm64-avvio-protetto` | Come gli scenari senza prefisso, per l'[installazione e le versioni](../kernel/arm64.md#installazione-e-versioni) su dischi virtuali |
| `arm64-difese`, `arm64-difese-thread` | Come sopra, con un processore esposto a Meltdown |
| `arm64-spegnimento-diretto` | Il kernel ferma gli altri processori e spegne la macchina attraverso il firmware |
| `uefi` | Il firmware esegue il programma UEFI, senza loader né kernel |

`cargo nova scenarios` li esegue tutti, senza usare più processori virtuali di quelli reali. Da `panic` a `stack`, da `liberata` a `utente-codice` e in `liberata-altro` il kernel deve segnalare l'errore e chiudere QEMU con esito negativo: è il risultato atteso.

`cargo nova run --scenario panic` ne esegue uno solo. `cargo nova run --image <file>` avvia un'immagine già pronta e scrive il log accanto a essa, con estensione `.log`.

**Che cosa dimostrano:** firmware, loader e kernel funzionano insieme in QEMU. Le immagini non hanno partizioni, non sono firmate per Secure Boot, tranne quelle temporanee di `avvio-protetto` e `rustysecurity-protetto`, e non vanno copiate su dischi o chiavette.

### Scenari ARM64

Gli scenari `arm64-*` avviano lo stesso kernel, compilato per ARM64, sulla macchina `virt` di QEMU con un processore emulato, di solito un Cortex-A76. Servono i pacchetti `qemu-system-arm` e `qemu-efi-aarch64`; per gli scenari `arm64-linux*` anche `gcc-aarch64-linux-gnu` e `libc6-dev-arm64-cross`, che `apt-get --no-install-recommends` non installa da solo.

```sh
cargo nova run --scenario arm64-avvio
```

`NOVA_QEMU_ARM64` indica un altro eseguibile di QEMU; `NOVA_ARM64_FIRMWARE_CODE` e `NOVA_ARM64_FIRMWARE_VARS`, insieme, un altro firmware. L'opzione `--kvm` qui non ha effetto.

### Con il processore reale

Con `--kvm`, `cargo nova run`, `scenarios` e `vm` usano il processore del computer invece dell'emulazione. Serve accesso a `/dev/kvm`: vedere [Accelerazione KVM](ambiente-windows-wsl.md#accelerazione-kvm-facoltativa).

```sh
cargo nova scenarios --kvm
```

Gli scenari delle difese, da `difese` a `difese-amd-messaggi`, restano in emulazione, perché richiedono un processore preciso. La CI e i comandi senza l'opzione usano sempre l'emulazione, che dà lo stesso risultato su ogni computer. Per misurare i tempi: `cargo nova run --scenario costo --kvm`.

Con `--kvm` le schermate attese hanno la trasparenza, che NOVA OS accende da solo se il computer è abbastanza veloce. Fa eccezione la prima schermata di accesso dopo l'accensione: nessuno ha ancora scelto un aspetto, e resta opaca.

### Se la prova non riesce

| Sintomo nella seriale | Causa probabile |
|---|---|
| `failed to load Boot0001 ... Not Found`, poi `Shell>` | Manca `EFI/BOOT/BOOTX64.EFI`, oppure il file non è valido |
| `limine: Loading executable`, poi nulla | Il kernel non è partito, oppure si è bloccato prima di usare la seriale |
| `NOVA OS: avvio impossibile` | Il caricatore in prova non ha letto un file o la configurazione: il messaggio indica quale |
| `[PANIC]` | Errore nel kernel o nel programma UEFI: il messaggio indica il punto. Per le eccezioni vedere la [guida della HAL](../kernel/hal.md) |
| `dati di avvio non validi` | Il kernel ha rifiutato ciò che ha ricevuto: vedere il [protocollo di avvio](../boot/protocollo-di-avvio.md) |
| Nessun testo | Il firmware non è partito: provare `cargo nova vm` |

Per vedere il contenuto dell'immagine: `mdir -/ -i target/nova/nova-avvio.img ::/`.

## Debug del kernel con GDB

`cargo nova debug --scenario <nome>` crea l'immagine, avvia la macchina ferma e mostra il comando da scrivere in un altro terminale:

```sh
gdb -x target/nova/nova-<nome>.gdb
```

GDB conosce già funzioni, righe, valori e sorgenti, anche quelli della libreria standard. Per esempio:

```text
(gdb) break nova_kernel::process::on_exception
(gdb) continue
(gdb) backtrace
(gdb) info threads
```

`info threads` elenca i processori della macchina, non i thread di NOVA OS. Ctrl+C nel terminale di `cargo nova` chiude tutto.

- Il kernel sta sempre nella stessa posizione, a differenza dell'avvio normale: l'immagine si usa solo per il debug.
- GDB si collega con un file temporaneo, non con una porta di rete: chi si collega controlla l'intera macchina.
- Nei programmi e nei servizi non è ancora previsto: la loro posizione cambia a ogni avvio, e GDB mostra solo le istruzioni.
- Gli scenari con un controllo dall'esterno possono fallire, perché la macchina resta ferma.

`cargo nova debug --check` prova da solo che GDB funzioni.

## Avvio del solo firmware

`cargo nova vm` avvia QEMU, senza finestra, rete o dischi, e osserva la porta seriale. Il comando riesce quando OVMF passa il controllo alla prima voce di avvio (`BdsDxe: starting`), poi chiude QEMU. Se il messaggio non arriva entro 60 secondi, il comando fallisce e mostra le ultime righe della seriale.

**Che cosa dimostra:** QEMU e il firmware funzionano. Nessun componente di NOVA OS viene avviato.

I percorsi predefiniti sono quelli del pacchetto `ovmf` di Ubuntu 24.04. Altrove si indicano i due file, che devono provenire dalla stessa build:

```sh
cargo nova vm --ovmf-code <file> --ovmf-vars <file>
```

Le stesse opzioni valgono per `cargo nova run` e `cargo nova scenarios`. In alternativa si usano le variabili `NOVA_OVMF_CODE` e `NOVA_OVMF_VARS`. `NOVA_QEMU` indica un eseguibile di QEMU diverso da `qemu-system-x86_64`. Il file delle variabili viene copiato in una cartella temporanea e l'originale non cambia.

## Versioni riproducibili

Lo stesso codice, compilato nella cartella `/nova-src`, dà gli stessi file su ogni computer. Per confrontarli:

```bash
cargo nova fingerprints > impronte.txt
```

Il file contiene l'impronta SHA-256 dell'avvio, del sistema e di ogni programma. Due file uguali indicano che i programmi sono identici. In un'altra cartella coincidono solo l'avvio e il sistema.

Un contenitore permette di avere `/nova-src` senza modificare il computer. I limiti sono nella [decisione 0168](../decisions/0168-versioni-riproducibili.md).

## CI

Il repository è privato e ogni esecuzione su GitHub consuma una quota mensile. Per questo i controlli si eseguono **in locale**, prima di ogni unione, sul contenuto esatto da unire:

- `cargo nova check` e `cargo nova scenarios --timeout 120`;
- se cambia la grafica, anche i passaggi di `.github/workflows/grafica.yml`, dalla cartella `graphics/`;
- se cambia la shell, dalla cartella `terminal/nova-brush/`, `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` e `cargo test --locked`;
- se cambia la voce, dalla cartella `voice/nova-voice/`, `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` e `cargo test --locked --features supporto --lib --examples`; per quella naturale, da `voice/nova-natural-voice/`, gli stessi comandi senza `--features supporto`;
- se cambia il programma dei modelli linguistici, dalla cartella `intelligence/nova-model-runner/`, `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` e `cargo test --release --locked`.

I risultati si riportano nella pull request.

I workflow partono soltanto a mano, dalla pagina **Actions** del repository. `.github/workflows/ci.yml` usa Ubuntu 24.04 e ha due lavori:

- formattazione, clippy e test, con un sostituto di QEMU;
- avvio reale di tutti gli scenari con `cargo nova scenarios --timeout 120`, perché queste macchine a volte sono molto più lente, seguito dalla controprova con un'immagine vuota, che deve fallire.

## Aggiornare la toolchain

Si modifica `channel` in `rust-toolchain.toml` con una pull request dedicata, insieme a `rust-version` in `Cargo.toml` e alla tabella dei requisiti, dopo aver eseguito `cargo nova check` e `cargo nova scenarios`. Le modifiche alla libreria standard vanno [riportate sulla nuova versione](../../third_party/rust-std/README.md).
