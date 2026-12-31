# Kernel su ARM64

Lo stesso kernel di x86-64 si compila per ARM64 e si avvia nella macchina `virt` di QEMU, con firmware UEFI e Limine. Il sistema completo arriva al desktop, con le applicazioni di NOVA OS. **Esiste solo in emulazione**: nessun computer ARM64 fisico è stato provato. Anche l'installazione funziona solo su dischi virtuali. Le scelte sono nelle decisioni [0296](../decisions/0296-kernel-su-arm64.md), [0297](../decisions/0297-memoria-e-processori-su-arm64.md), [0347](../decisions/0347-programmi-su-arm64.md), [0348](../decisions/0348-interrupt-dei-dispositivi-su-arm64.md), [0349](../decisions/0349-driver-su-arm64.md), [0343](../decisions/0343-sistema-completo-su-arm64.md), [0345](../decisions/0345-programmi-linux-su-arm64.md) e [0391](../decisions/0391-installazione-su-arm64.md).

## Che cosa funziona

| Parte | Come | Prova |
|---|---|---|
| Avvio e dati del loader | Limine, stesse richieste e stessi controlli di x86-64 | `arm64-avvio`, `arm64-dati` |
| Messaggi | Porta seriale PL011 e schermo del firmware | `arm64-avvio`, `arm64-dati` |
| Eccezioni | Tabella con 16 ingressi, motivo e registri in ogni messaggio, stack di emergenza se il principale è esaurito | da `arm64-interruzione` a `arm64-stack` |
| Memoria | Tabelle a quattro livelli per le due metà dello spazio; nessuna pagina scrivibile è eseguibile | `arm64-memoria`, da `arm64-liberata` a `arm64-utente-codice` |
| Interrupt e tempo | Controller GICv3, timer e contatore del processore | `arm64-tempo` |
| Processori e thread | Avvio attraverso il firmware (PSCI), messaggi tra processori, scheduler comune | `arm64-processori`, `arm64-thread` |
| Estensioni di virtualizzazione | Se il firmware parte al livello di eccezione 2, come in molti computer reali, il kernel vi resta (VHE); sui processori più vecchi usa il livello 1 | `arm64-virtualizzazione` |
| Programmi | Processi isolati, thread, messaggi, memoria condivisa, limiti e gestore dei servizi | [Programmi](#programmi) |
| Dispositivi PCI | Registri, memoria e interrupt affidati a un programma; i messaggi passano dal controller ITS | `arm64-dispositivi` |
| Driver e servizi | Gli stessi di x86-64, compilati per ARM64 | [Driver](#driver) |
| Sistema completo | Programma iniziale, servizi, desktop e applicazioni | [Sistema completo](#sistema-completo) |
| Programmi per Linux | Quelli per ARM64, con lo stesso traduttore di x86-64 | [Programmi per Linux](#programmi-per-linux) |
| Installazione e versioni | Programma di scelta, installazione, aggiornamenti e Secure Boot con chiavi di prova | [Installazione e versioni](#installazione-e-versioni) |
| Spegnimento | Attraverso il firmware (PSCI) | `arm64-spegnimento-diretto` |

`cargo nova run --scenario arm64-avvio` ne esegue uno. I pacchetti necessari e le variabili di ambiente sono in [Build e test](../development/build-e-test.md#scenari-arm64).

## Programmi

Un programma chiama il kernel con `svc #0x80`: numero in `x8`, argomenti da `x0` a `x2`, risultato in `x0`. Gli altri registri non cambiano. Le chiamate e gli errori sono quelli di [x86-64](processi.md#chiamate-al-kernel), e i programmi usano le stesse funzioni di `nova-rt`.

| Scenario | Processore emulato | Che cosa prova |
|---|---|---|
| `arm64-processo` | Cortex-A76 | Avvio, chiamate, fine e memoria recuperata |
| `arm64-isolamento` | Cortex-A76 | Memoria del kernel e di altri programmi, istruzioni e registri vietati |
| `arm64-difese`, `arm64-difese-thread` | A64FX, esposto a Meltdown | Come sopra e con più thread, con le tabelle separate |
| `arm64-messaggi` | Cortex-A72 | Handle, messaggi e attese |
| `arm64-thread-programmi` | Cortex-A76, livello di eccezione 2 | Programmi con più thread, che terminano in ogni modo |
| `arm64-condivisa`, `arm64-quote`, `arm64-servizi` | Cortex-A76 | Memoria condivisa, limiti, gestore dei servizi |

Le difese dagli attacchi speculativi sono in [Esecuzione speculativa](esecuzione-speculativa.md#arm64).

## Driver

I driver sono gli stessi di x86-64. Ognuno dichiara le architetture per cui è compilato e provato.

| Scenario | Che cosa prova |
|---|---|
| `arm64-dispositivi`, `arm64-driver` | Uso diretto di un dispositivo; driver scelti, controllati e riavviati dal gestore |
| `arm64-iommu` | Ogni dispositivo raggiunge solo la memoria del suo driver, con l'unità SMMUv3 |
| `arm64-disco`, `arm64-disco-nvme` | Settori letti e scritti su dischi VirtIO e NVMe |
| `arm64-file`, `arm64-volumi` | File, cartelle, permessi e partizioni |
| `arm64-rete`, `arm64-rete-intel` | Pacchetti, indirizzo e connessioni TCP, con una scheda virtuale e una Intel emulata |
| `arm64-input`, `arm64-usb` | Tastiera, mouse e tocco, virtuali e USB |
| `arm64-chiavetta`, `arm64-dischi-esterni` | Dischi USB, anche collegati e tolti a computer acceso |
| `arm64-schermo`, `arm64-audio`, `arm64-audio-hda` | Immagini su due schermi; suono riprodotto e registrato, con schede virtuali e Intel HDA |

Tutti usano l'[isolamento dei dispositivi](dispositivi.md#isolamento-della-memoria), tranne `arm64-dispositivi`, che prova un computer senza.

SATA, schermo del firmware, Wi-Fi e appunti condivisi non sono ancora dichiarati per ARM64: il gestore dei dispositivi rifiuta i loro driver.

## Sistema completo

Il programma iniziale, i servizi, il desktop e le applicazioni di NOVA OS sono gli stessi di x86-64. Le applicazioni usano la [libreria standard](../development/libreria-standard.md), compilata per ARM64 con il target `aarch64-unknown-nova`: a differenza del kernel, può usare virgola mobile e registri vettoriali.

| Scenario | Che cosa prova |
|---|---|
| `arm64-sistema` | Avvio dal disco, ripresa dopo l'interruzione di ogni componente, chiusura |
| `arm64-kit`, `arm64-archivio` | Applicazioni compilate per ARM64 con il [kit](../development/kit-applicazioni.md), e scaricate da un archivio che contiene anche quelle per x86-64 |
| `arm64-std`, `arm64-shell` | Libreria standard e script di shell |
| `arm64-identita`, `arm64-permessi`, `arm64-pacchetti` | Utenti, applicazioni isolate, pacchetti firmati |
| `arm64-copie`, `arm64-riparazione-esterna` | Copie di sicurezza e riparazione di un disco USB |
| `arm64-grafica`, `arm64-finestre`, `arm64-interazione` | Disegno, finestre, mouse, tastiera e tocco |
| `arm64-accesso`, `arm64-desktop`, `arm64-launcher`, `arm64-controlli` | Accesso, desktop virtuali, launcher con riavvio, controlli rapidi |
| `arm64-impostazioni`, `arm64-impostazioni-rete`, `arm64-rustyfiles`, `arm64-rustystore`, `arm64-shell-dal-vivo` | Applicazioni |
| `arm64-nomi-cifrati` | Connessioni cifrate con TLS |

Ogni immagine si confronta con quella che lo stesso programma disegna su Linux x86-64. Pochi punti differiscono di un'unità: i processori ARM64 uniscono una moltiplicazione e la somma che segue, e arrotondano una volta sola.

## Programmi per Linux

Si eseguono programmi per Linux ARM64, senza modificarli: vedere [Programmi per Linux](../compat/programmi-linux.md#processori-arm64). Quelli per x86-64 no.

| Scenario | Che cosa prova |
|---|---|
| `arm64-linux`, `arm64-linux-dinamico` | Un programma statico e uno con le librerie di Ubuntu |
| `arm64-linux-thread`, `arm64-linux-segnali` | Thread; segnali, con tutti i registri conservati |
| `arm64-linux-rete` | Connessioni, con e senza il permesso |
| `arm64-linux-shell`, `arm64-linux-terminale` | `dash`, `bash`, `less`, `nano` e comandi di Ubuntu |
| `arm64-linux-pacchetti` | Applicazioni da pacchetti firmati, con i soli permessi concessi |

## Installazione e versioni

Funzionano come su x86-64: vedere [Versioni del sistema](../boot/versioni-del-sistema.md). Il firmware avvia `BOOTAA64.EFI`, che è lo stesso programma di scelta compilato per ARM64. Un'immagine del sistema dichiara il processore, e quella per un altro viene rifiutata prima di scrivere sul disco.

| Scenario | Che cosa prova |
|---|---|
| `arm64-installazione`, `arm64-installazione-nvme` | Installazione accanto a un altro sistema, su dischi VirtIO e NVMe |
| `arm64-supporto`, `arm64-installazione-guidata` | Installazione da un supporto avviabile, anche con il programma grafico |
| `arm64-sistema-usb` | Sistema avviato da un disco USB |
| `arm64-riparazione`, `arm64-recupero` | Riparazione del disco e reinstallazione |
| `arm64-versione-nuova`, `arm64-versione-errata`, `arm64-versione-fallita` | Versione in prova, confermata o abbandonata |
| `arm64-aggiornamento`, `arm64-aggiornamento-rete` | Aggiornamento da un file e dalla rete |
| `arm64-avvio-protetto` | Con Secure Boot parte solo ciò che è firmato, o che ha l'impronta attesa |
| `arm64-spegnimento` | Il desktop spegne il computer |

## Come è diviso il codice

- `kernel/nova-hal/src/lib.rs` ha un solo elenco di nomi esportati: un'architettura che non li offre tutti non compila.
- `kernel/nova-hal/src/paging.rs` contiene l'algoritmo delle tabelle di pagina, comune. Ogni architettura descrive solo il formato di una voce e come attivare le tabelle. Le prove su Linux usano entrambi i formati.
- `kernel/nova-hal/src/aarch64/` contiene il resto. In `missing.rs` c'è ciò che manca: la risposta è «assente», dove il kernel la prevede, oppure un panic che indica la parte. Niente finge di riuscire.
- Il kernel comune non ha codice per una sola architettura, tranne il punto di ingresso in `entry.rs`.

## Differenze da x86-64

- I processori scartano le traduzioni degli indirizzi con un'istruzione che li raggiunge tutti: non servono messaggi e risposte.
- Il contatore del tempo è nel processore, e la sua frequenza la scrive il firmware. Non si misura.
- La divisione per zero non provoca un'eccezione, quindi non esiste `arm64-divisione`.
- Le protezioni SMEP e SMAP qui si chiamano PXN e PAN. La prima c'è sempre, la seconda sui processori dal 2017 circa.
- Per fermarsi dopo un errore, il kernel invia agli altri processori un interrupt normale: uno che tiene gli interrupt disabilitati senza attendere un blocco si ferma solo quando li riabilita.

## Limiti attuali

- Manca la sospensione: il desktop non la offre.
- Secure Boot usa chiavi di prova. La chiavetta per i computer fisici, le versioni da pubblicare e il caricatore di NOVA OS esistono solo per x86-64.
- Un'applicazione va compilata per ARM64: quelle per x86-64 sono [rifiutate](../apps/pacchetti.md#manifesto). I programmi di ArtCraft e gli altri scaricati per le prove esistono solo per x86-64.
- La voce naturale richiede un processore x86-64; resta l'altra voce, non provata qui.
- Il programma dei modelli linguistici esiste solo per x86-64: su ARM64 l'intelligenza artificiale locale risponde che non è disponibile.
- Le connessioni cifrate preferiscono ChaCha20 ad AES: un programma non può sapere se il processore ha istruzioni per AES.
- L'isolamento dei dispositivi richiede unità SMMUv3 conformi alla specifica. Resta spento con quelle precedenti, con i modelli dai difetti noti e se il firmware riserva aree di memoria a un dispositivo.
- Si usa un solo ITS. Senza ITS, o senza la tabella ACPI IORT, i dispositivi non inviano interrupt e il kernel lo scrive all'avvio.
- Un programma che compila codice mentre è in esecuzione, o che legge i registri con la descrizione del processore, termina: usa istruzioni che il kernel vieta.
- QEMU non simula la cache delle istruzioni: che il kernel la allinei dopo aver scritto del codice si vedrà solo su un computer reale.
- Con il firmware AAVMF 2024.02 di Ubuntu, l'emulatore a volte si blocca prima che il kernel parta: la seriale mostra solo la riga del firmware. È successo soprattutto con `arm64-thread`, anche prima dei programmi. La causa non è nota; basta ripetere lo scenario.
- Se il computer che esegue l'emulatore è molto occupato, alcune prove con tempi stretti possono fallire. È successo una volta con `arm64-permessi`, dove due suoni devono seguirsi da vicino, e una con `arm64-impostazioni`, per un'immagine non aggiornata in tempo. Ripetuti, passano entrambi.
- La porta seriale e l'orologio della scheda hanno gli indirizzi della macchina `virt`. Altrove il kernel non scrive nulla sulla seriale.
- Il controller degli interrupt deve essere GICv3 o GICv4 e le tabelle ACPI devono esserci: con GICv2, come sul Raspberry Pi 4, o con le sole tabelle Device Tree, il kernel si ferma.
- I core veloci e quelli a basso consumo non si distinguono, e le cache condivise non sono lette dal firmware.
