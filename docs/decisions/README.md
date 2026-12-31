# Registro delle decisioni

Il registro riassume lo stato delle decisioni di NOVA OS e rimanda alla specifica REV20, che resta la fonte vincolante. In caso di differenze prevale la specifica.

Ultimo allineamento: REV20, 27 dicembre 2026. "DO" indica il Documento operativo per Claude Code, contenuto nella specifica.

## Stati

- **Approvata:** decisa ad alto livello. I dettagli tecnici possono essere ancora aperti.
- **Proposta:** soluzione candidata, da confermare.
- **Aperta:** nessuna scelta effettuata.

## Decisioni approvate

| Area | Decisione | Fonte |
|---|---|---|
| Linguaggio | Rust come linguaggio principale; sempre Rust per i programmi del progetto, altri linguaggi solo se motivati nel resto | Cap. 2; REV13, cap. 3; REV15 |
| Architetture | x86-64 per prima, ARM64 per seconda | Cap. 4; REV9 |
| Kernel | Ibrido e modulare | Cap. 5 |
| Processi | Spazi di indirizzamento separati, capability e sandbox | Cap. 6 |
| Scheduler | Ibrido/adattivo, con policy deterministiche | Cap. 7 |
| Avvio | UEFI con soluzione di boot esistente; NOVA Boot Manager in seguito | Cap. 10 |
| Driver | Modello misto kernel-space e user-space | Cap. 11 |
| Storage | API NOVA Storage astratta; nessun filesystem proprietario iniziale | Cap. 12 |
| Pacchetti | Formato nativo e compatibilità Linux | Cap. 14-15 |
| Aggiornamenti | Atomici, firmati, con rollback | Cap. 16; REV6 |
| Grafica | Toolkit NOVA in Rust; Graphics Server e Compositor in user-space | Cap. 17 |
| AI | Facoltativa, senza accesso diretto al kernel né privilegi propri | Cap. 20; REV5 |
| Autonomia | Funzioni essenziali senza rete, account, cloud o AI | REV5 |
| Browser | NOVA Browser, in Rust, con Servo come motore isolato, l'unica parte che può contenere librerie C e C++. Si installa a parte. Telemetria e sync disattivati. Approvata da Il Señor il 26 e il 28 dicembre 2026 | Cap. 22; [0089](0089-motore-e-nome-del-browser.md), [0229](0229-servo-in-nova-os.md), [0238](0238-siti-veri.md) |
| Vault | RustyVault (era NOVA Vault), locale e cifrato, con backup su supporto esterno | Cap. 23; REV15 |
| Nomi delle applicazioni | Famiglia Rusty per le applicazioni native, a partire da RustyFiles; NOVA resta alla piattaforma. Il browser resta NOVA Browser. Questioni aperte da R-02 a R-06 | REV15 |
| Gestione applicazioni e servizi | Application Manager e Service Manager in user-space | REV4 |
| Versioni | `MAJOR.MINOR.PATCH`; canali Stable, Beta e Developer | REV7 |
| Desktop | Struttura della shell e accessibilità integrata | REV8 |
| Ecosistema | SDK orientato inizialmente a Rust; distribuzione possibile anche fuori dallo Store | REV10 |
| Licenze e governance | Principi approvati; licenze e forma della governance ancora aperte | REV11 |
| Sviluppo | Prima in QEMU, a fasi incrementali con test | Cap. 25 |
| Toolchain | Rust 1.100.1, fissata in `rust-toolchain.toml` (era A-04) | PR 1, 26 dicembre 2026 |
| Direzione grafica | Logo, tre temi, Noto Sans e tappe G1-G3; voci da G-01 a G-06 in [Stato e piano](../design/NOVA_UI_IMPLEMENTATION_STATUS.md) | REV14 |
| Roadmap | Fasi 0-19 del DO, cap. 6 (era A-02); `std` di Rust nella Fase 8 e compatibilità Linux nella Fase 14B. Questioni aperte da S-01 a S-03 | [0001](0001-roadmap-a-fasi.md); REV16 |
| Accesso a UEFI | Libreria `uefi`, versione bloccata, solo per il programma della Fase 1 | [0002](0002-libreria-uefi.md) |
| Loader iniziale | Limine 12.11.3, eccezione temporanea alla regola dei programmi in Rust, fino a NOVA Boot Manager | [0003](0003-limine.md) |
| Protocollo di avvio | Struttura NOVA versionata, copiata e validata dal kernel; nessun allocatore prima della Fase 3 | [0004](0004-protocollo-di-avvio.md) |
| Memoria del kernel | Mappe di bit, tabelle di pagina proprie, nessuna pagina scrivibile ed eseguibile, heap con `linked_list_allocator`. Approvata per delega, da rivedere | [0005](0005-memoria.md) |
| Interrupt e tempo | APIC locale, orologio dal contatore ACPI, timer su richiesta, lavoro rinviato. Approvata per delega, da rivedere | [0006](0006-interrupt-e-tempo.md) |
| Processori | Avvio con codice proprio, fino a 64, coordinati da messaggi. Approvata per delega, da rivedere | [0007](0007-piu-processori.md) |
| Schede di rete fisiche | Prima Intel 82574L e 82576, che QEMU simula, con lo stesso driver di quella virtuale. Approvata per delega, da rivedere | [0181](0181-schede-di-rete-intel.md) |
| VPN | WireGuard come primo protocollo, con librerie mature e nessuna trasmissione senza consenso. Approvata da Il Señor il 27 dicembre 2026. Realizzata | [0195](0195-vpn-wireguard.md), [0197](0197-protocollo-wireguard.md), [0198](0198-servizio-vpn.md), [0199](0199-chiavi-e-conferme-vpn.md) |
| Schede audio fisiche | Intel HDA, con lo stesso driver di quella virtuale e percorsi cercati in ogni codec. Approvata per delega, da rivedere | [0183](0183-schede-audio-hda.md) |
| Cuffie e casse USB | Classe audio 1.0, nel driver del controller. Si usa l'ultimo dispositivo collegato. Approvata per delega, da rivedere | [0184](0184-cuffie-e-casse-usb.md) |
| Dispositivo audio | Uno per tutto il computer, scelto da chi ne controlla il volume, con il nome dato dal dispositivo. Approvata per delega, da rivedere | [0187](0187-scelta-del-dispositivo-audio.md) |
| Suono dei programmi Linux | Dispositivi di ALSA e `/dev/dsp`, con conversione nel traduttore. Approvata per delega, da rivedere | [0188](0188-suono-dei-programmi-linux.md), [0192](0192-suono-linux-alsa.md) |
| Schede a computer acceso | Avvisi di PCI Express seguiti da un thread del kernel, indirizzi nelle finestre del firmware. Approvata per delega, da rivedere | [0185](0185-schede-a-computer-acceso.md) |
| Dischi interni a computer acceso | Usati come dischi esterni, mai al posto di quello del sistema. Approvata per delega, da rivedere | [0191](0191-dischi-a-computer-acceso.md) |
| Periferiche Thunderbolt | Attive solo dopo l'autorizzazione dell'utente, che si può revocare. Approvata da Il Señor il 27 dicembre 2026. Pronte l'attesa di ogni scheda collegata a computer acceso ([0220](0220-schede-in-attesa.md)), l'autorizzazione permanente e la revoca ([0221](0221-schede-ricordate-e-revoca.md)) e le finestre ([0219](0219-pagina-delle-schede.md)); mancano le prese Thunderbolt | [0194](0194-autorizzazione-thunderbolt.md) |
| Topologia | Prima un core libero, poi il tipo adatto alla classe, poi vicino ai dati del thread. Approvata per delega, da rivedere | [0180](0180-topologia-dei-processori.md) |
| Memoria vicina | Pagine dal nodo del processore che le chiede, poi da dove ce ne sono di più. Approvata per delega, da rivedere | [0186](0186-memoria-vicina.md) |
| Thread e scheduler iniziale | Precedenza limitata per Critical e Realtime, tempo proporzionale per le altre classi, elenco unico. Approvata per delega, da rivedere | [0008](0008-thread-e-scheduler.md) |
| Processi | Memoria separata, programmi ELF rilocabili, chiamate provvisorie. Approvata per delega, da rivedere | [0009](0009-processi-e-chiamate.md) |
| Handle e messaggi | Diritti revocabili, canali con code limitate, mittente garantito dal kernel. Approvata per delega, da rivedere | [0010](0010-handle-e-messaggi.md) |
| Avvio di programmi e servizi | Avvio diretto con risorse esplicite, gestore senza privilegi, riavvii limitati. Approvata per delega, da rivedere | [0011](0011-avvio-e-servizi.md) |
| Dispositivi e driver | Primi driver in programmi isolati, uso esclusivo, ripristino a fine uso, VirtIO. Approvata per delega, da rivedere | [0012](0012-dispositivi-e-driver.md) |
| Gestore dei dispositivi | Programma senza privilegi; dichiarazione dei driver con soli campi verificati; controlli periodici e riavvii limitati. Approvata per delega, da rivedere | [0013](0013-gestore-dei-dispositivi.md) |
| Isolamento dai dispositivi | Intel VT-d: ogni dispositivo raggiunge solo la memoria del proprio driver; se l'unità manca il kernel lo segnala. Approvata per delega, da rivedere | [0014](0014-isolamento-dei-dispositivi.md) |
| Dischi | Protocollo unico per tutti i dischi, scritture permanenti solo dopo uno svuotamento. Approvata per delega, da rivedere | [0015](0015-dispositivi-a-blocchi.md) |
| Memoria condivisa | Oggetto del kernel con dimensione fissa, diritti di lettura e scrittura, collegabile a un dispositivo. Approvata per delega, da rivedere | [0016](0016-memoria-condivisa.md) |
| Trasferimenti dei dischi | Direttamente tra disco e memoria del client, fino a 1 MiB per richiesta. Approvata per delega, da rivedere | [0017](0017-trasferimenti-dei-dischi.md) |
| Filesystem della prima versione | ext4 tramite `rsext4`, dietro un'interfaccia comune. Approvata per delega, da rivedere | [0018](0018-filesystem.md) |
| File e permessi | Servizio isolato; ogni canale vale per una cartella, con diritti di lettura e scrittura. Approvata per delega, da rivedere | [0019](0019-servizio-dei-file.md) |
| Thread dei programmi | Stack creati e protetti dal kernel, attese sul valore in memoria, fino a 32 per processo. Approvata per delega, da rivedere | [0020](0020-thread-dei-programmi.md) |
| Flussi, programmi da file e data | Oggetto dedicato ai byte, copia del programma nel kernel, data letta dal loader. Approvata per delega, da rivedere | [0021](0021-flussi-programmi-e-data.md) |
| Libreria standard | `std` di Rust con modifiche circoscritte, legate alla versione della toolchain (S-01). Approvata per delega, da rivedere | [0022](0022-libreria-standard.md) |
| Parti dei dischi | Il driver limita ogni client alla parte concessa, per esempio una partizione. Approvata per delega, da rivedere | [0023](0023-parti-dei-dischi.md) |
| Volumi | Un servizio dei file isolato per ogni volume in uso, nessun albero comune dei percorsi. Approvata per delega, da rivedere | [0024](0024-gestore-dei-volumi.md) |
| Programma iniziale | Riceve ogni risorsa dal kernel e avvia i gestori e la sessione; volume indicato nei parametri di avvio. Approvata per delega, da rivedere | [0025](0025-programma-iniziale.md) |
| Servizi con dipendenze | Dipendenze dichiarate, che sono anche i soli servizi raggiungibili; avvio su richiesta con richieste in coda. Approvata per delega, da rivedere | [0026](0026-servizi-con-dipendenze.md) |
| Identità | Un canale per ruolo, amministrazione separata e a tempo, password con Argon2id, ospite temporaneo. Approvata per delega, da rivedere | [0029](0029-identita.md) |
| Permessi | Regole fisse per profilo, scelte degli utenti, consegna dei soli handle concessi. Approvata per delega, da rivedere | [0030](0030-permessi.md) |
| Pacchetti nativi | Un file firmato con Ed25519, senza comandi di installazione. Approvata per delega, da rivedere | [0060](0060-formato-dei-pacchetti.md) |
| Segreti | Cifrati con una chiave che deriva dalla password; uno spazio per ogni applicazione. Approvata per delega, da rivedere | [0031](0031-segreti.md) |
| Piano di installazione | Anteprima di ciò che si perde, poi scrittura solo se il disco non è cambiato; accanto ad altri sistemi solo nello spazio libero. Approvata per delega, da rivedere | [0078](0078-piano-di-installazione.md) |
| Installazione su un disco | Stessa immagine firmata degli aggiornamenti; lo stato delle versioni si scrive per ultimo, così un'installazione interrotta non si avvia. Approvata per delega, da rivedere | [0079](0079-installazione-su-disco.md) |
| Volume del sistema | In sola lettura, garantita dal driver del disco: resta identico all'immagine firmata. Approvata per delega, da rivedere | [0080](0080-volume-del-sistema-in-sola-lettura.md) |
| Riparazione | Reinstallazione da un'immagine firmata, conservando i dati, oppure ritorno alla versione precedente. Approvata per delega, da rivedere | [0081](0081-riparazione.md) |
| Riparazione dei dati | Controllo completo di ext4 in Rust; si corregge solo ciò che non elimina nulla, altrimenti non si scrive. Approvata per delega, da rivedere | [0169](0169-controllo-ext4.md) |
| Riparazione che elimina | Solo dopo aver tentato il recupero, mostrato i dati persi e ricevuto una conferma per ogni file. Approvata da Il Señor il 27 dicembre 2026, realizzata, tranne la finestra per l'utente | [0193](0193-riparazione-che-elimina.md) |
| Supporto di installazione | Un solo supporto per installare e riparare, con un ambiente minimo e il supporto in sola lettura. Approvata per delega, da rivedere | [0082](0082-supporto-di-installazione.md) |
| Spegnimento | Registri e valori delle tabelle ACPI, senza eseguire codice del firmware. Approvata per delega, da rivedere | [0083](0083-spegnimento.md) |
| Diagnostica | Resoconto di testo a ogni avvio, solo locale e senza dati personali. Approvata per delega, da rivedere | [0085](0085-diagnostica-locale.md) |
| Password | Proposte solo alla stessa origine, 20 caratteri casuali, avvisi che non bloccano. Approvata per delega, da rivedere | [0086](0086-regole-delle-password.md) |
| Dischi NVMe | Stesso driver dei dischi virtuali, una richiesta alla volta, settori da 512 byte. Approvata per delega, da rivedere | [0088](0088-dischi-nvme.md) |
| Tastiere e mouse USB | Un driver per controller xHCI, che appare come un solo dispositivo di input. Approvata per delega, da rivedere | [0110](0110-tastiere-e-mouse-usb.md) |
| Dischi USB | Nello stesso driver, con canali separati da tastiere e mouse. Approvata per delega, da rivedere | [0111](0111-dischi-usb.md) |
| Copie di sicurezza | Archivio cifrato a parti, con chiave di recupero su carta. Le copie durano 90 giorni, scelta di Il Señor del 26 dicembre 2026. Approvata per delega, da rivedere | [0077](0077-copie-di-sicurezza.md) |
| Limiti delle risorse | Per un processo e tutti i suoi discendenti: pagine, thread, tempo e urgenza. Approvata per delega, da rivedere | [0032](0032-limiti-delle-risorse.md) |
| Librerie grafiche | `vello_cpu` e `parley` per il renderer software e il testo, dietro la scena di `nova-ui-core`; per ora solo nel prototipo su Linux. Approvata da Il Señor il 26 dicembre 2026 | [Confronto](../design/NOVA_GRAPHICS_LIBRARIES.md) |
| Interazione | NOVA Interaction Engine: gesti e clic configurabili, Edit Mode, profili di soli dati; driver di input nella Fase 12, servizio nella 13. Questioni aperte da I-01 a I-03 | [REV17](../../NOVA_OS_CLAUDE_CODE_MASTER_SPECIFICATION_REV17.md); REV19, cap. 3 |
| Suoni di sistema | 40 suoni ufficiali, NOVA Sound Manager, cinque profili e tappe S1-S6 | [0059](0059-suoni-di-sistema.md); REV18 |
| Edizioni | NOVA OS Light, Pro e AI Integrated, da un solo codice; sostituiscono l'edizione unica della REV7. Questioni aperte da E-01 a E-06 | REV19, cap. 2.1 e 7 |
| Prestazioni | NOVA Adaptive Performance Engine e gestione progressiva della memoria; i valori di RAM e disco sono obiettivi da misurare | REV19, cap. 2.1 |
| Statistica di avanzamento | Chiesta da Il Señor il 26 dicembre 2026. Pesi delle fasi approvati da Il Señor il 27 dicembre 2026. Voci e valore di metà per ciò che funziona solo in QEMU sono scelti per delega, da rivedere | [Avanzamento](../avanzamento.md) |
| Strumenti | Installazione autonoma se sicura e reversibile; autorizzazione negli altri casi | REV13 |

## Proposte

| Tema | Candidato | Fonte |
|---|---|---|
| Caricatore di avvio | Programma proprio in Rust, per ora in prova. Limine resta il loader del sistema | [0182](0182-caricatore-in-rust.md) |
| Shell | `brush`, compatibile con bash e in Rust. Si usa in RustyTerminal, con comandi propri per i file; da rivedere | [0251](0251-shell.md), [0284](0284-shell-dal-vivo.md), [0295](0295-comandi-per-i-file.md) |
| Caratteri cinesi, giapponesi e coreani | Pacchetti da installare a parte, scelta di Il Señor del 28 dicembre 2026. Piano approvato, prime tre tappe realizzate | [0252](0252-caratteri-cjk.md) |
| Rendering | `wgpu`, da validare | Cap. 17 |
| Eseguibili nativi | ELF, da validare | REV4, cap. 36.3 |
| Estensione dei pacchetti | `.nova`, provvisoria | Cap. 14 |
| Stack TCP/IP | `smoltcp` tra le librerie da valutare | Cap. 13.10 |
| Struttura del repository | Indicativa, da adattare con ADR | Cap. 24; DO, cap. 4 |

## Proposte della REV19

| ID | Proposta di Claude Code, non approvata | Fonte |
|---|---|---|
| T-01, T-02 | Priorità tra regole e profili; profili iniziali modificabili con originale conservato | REV19, cap. 3.8 |
| T-03 | Unione dei moduli equivalenti della REV4 e della REV19 | REV19, cap. 4.2 |
| T-04 | Interventi sui componenti esistenti | REV19, cap. 5 |
| T-05 | Tappe P1-P9, ciascuna con il proprio checkpoint | REV19, cap. 6 |
| T-06 | Suoni di riscontro tramite NOVA Sound Manager; documenti scritti con la tappa del componente | REV19, cap. 3.8 |

## Questioni aperte della REV20

| ID | Questione | Fonte |
|---|---|---|
| Q-01 | Chi può revocare la chiave persa o rubata di chi pubblica un'applicazione | [0118](0118-cambio-di-chiave.md) |
| Q-02 | Frequenza della ricerca degli aggiornamenti e consenso dell'utente: una al giorno, solo se l'utente lo sceglie, dal piano approvato il 28 dicembre 2026 ([0235](0235-ricerca-giornaliera.md)). Resta aperta la pubblicazione. Server scelto da Il Señor il 28 dicembre 2026: GitHub Releases, in un repository pubblico separato e gratuito | [0119](0119-ricerca-delle-versioni.md) |
| Q-03 | Libreria vocale del lettore dello schermo. Scelta: `espeak-ng` in un programma separato, [0172](0172-voce-italiana.md) | REV20, cap. 3 |
| Q-04 | Diritti sui formati exFAT e NTFS, prima di distribuire il sistema | [0116](0116-exfat.md), [0122](0122-ntfs.md) |
| Q-05 | Prove su un computer reale e dispositivi da usare | REV20, cap. 3 |

## Decisioni aperte nate nella Fase 0

| ID | Questione | Situazione | Quando serve |
|---|---|---|---|
| A-01 | Licenza del codice e della documentazione | La REV11 rinvia la scelta a un'analisi tecnica e legale | Prima di accettare contributi esterni o distribuire |
| A-03 | Condivisione di `.vscode/` | `.gitignore` esclude la cartella, mentre la Fase 0 chiede di configurare VS Code. La guida descrive la configurazione; resta da decidere se condividere anche alcuni file | Quando servirà una configurazione comune |
| A-05 | Canale per segnalare vulnerabilità | Richiesto dalla REV11, non ancora definito | Prima di una distribuzione pubblica |

## Decisioni aperte per le fasi successive

| Tema | Fonte |
|---|---|
| Bootloader definitivo (NOVA Boot Manager) e Secure Boot: chi firma, con quale chiave e se passare da Microsoft; per la prova in QEMU vedere la [0280](0280-avvio-protetto.md) | Cap. 10; DO, cap. 8 |
| Scheduler definitivo: profili ed energia; l'uso della topologia è provvisorio, nella [0180](0180-topologia-dei-processori.md) | Cap. 7; DO, cap. 8 |
| ABI, syscall, IPC e revoca delle capability | Cap. 6.7 e 9; DO, cap. 8 |
| Filesystem definitivo e strategia A/B; per la prima versione vedere la [0018](0018-filesystem.md) | Cap. 12 e 16; DO, cap. 8 |
| Backend grafici, GPU e hardware di riferimento | Cap. 17; REV9 |
| ABI Linux iniziale | Cap. 15 |
| Modelli e runtime AI | Cap. 20 |
| Requisiti hardware numerici | REV9 |
| Durata del supporto delle release | REV7 |
| Governance, titolarità e registrazione del marchio | REV11 |
| Condizioni dello Store e servizi di supporto | REV10; REV12 |

## Punti della specifica da chiarire

| ID | Osservazione | Fonte |
|---|---|---|
| C-01 | Il cap. 13 lascia da decidere la collocazione dello stack di rete; la Fase 10 lo indica già come ibrido | Cap. 13.2 e 13.12; DO, cap. 6 |
| C-02 | Convivono due classificazioni hardware: Tier 1-4 e NOVA Certified, Compatible, Experimental, Unsupported | Cap. 11.5; REV9, cap. 7 |
| C-03 | Il DO rimanda a moduli del Vault "elencati nella REV11", ma quella revisione non li contiene; il Vault è descritto nel cap. 23 | DO, cap. 4 |
| C-04 | La struttura proposta usa un file `LICENSE` nel cap. 24 e una cartella `LICENSES/` nel DO. Qui si usa la cartella, senza scegliere una licenza | Cap. 24; DO, cap. 4 |
| C-05 | Power Manager non è assegnato ad alcuna delle Fasi 0-19. Il Performance Engine ha una collocazione solo proposta, le tappe P1-P9 della REV19 | Cap. 27.3; REV4, cap. 41-42; DO, cap. 6; REV19, cap. 6 |
| C-06 | La Shell (Fase 13) avvia applicazioni, ma l'Application Manager è nella Fase 14 | DO, cap. 6 |

I chiarimenti vanno riportati in una nuova revisione della specifica, senza modificare quelle esistenti.

## Aggiungere una decisione

1. Copiare [`0000-modello.md`](0000-modello.md) in `NNNN-titolo-breve.md`, con il primo numero libero.
2. Compilare alternative, conseguenze e reversibilità, con stato "Proposta".
3. Attendere l'approvazione esplicita del responsabile del progetto.
4. Aggiornare stato e registro. Una decisione superata resta nel repository, con il rimando a quella che la sostituisce.

## Decisioni registrate

| Numero | Decisione | Stato |
|---|---|---|
| [0001](0001-roadmap-a-fasi.md) | Roadmap a Fasi | Approvata |
| [0002](0002-libreria-uefi.md) | Libreria `uefi` per il programma della Fase 1 | Approvata |
| [0003](0003-limine.md) | Limine come loader iniziale | Approvata |
| [0004](0004-protocollo-di-avvio.md) | Protocollo di avvio e proprietà iniziale della memoria | Approvata |
| [0005](0005-memoria.md) | Gestione della memoria del kernel | Approvata per delega, da rivedere |
| [0006](0006-interrupt-e-tempo.md) | Interrupt, orologio e timer | Approvata per delega, da rivedere |
| [0007](0007-piu-processori.md) | Avvio e coordinamento dei processori | Approvata per delega, da rivedere |
| [0008](0008-thread-e-scheduler.md) | Thread del kernel e scheduler iniziale | Approvata per delega, da rivedere |
| [0009](0009-processi-e-chiamate.md) | Processi e prime chiamate al kernel | Approvata per delega, da rivedere |
| [0010](0010-handle-e-messaggi.md) | Handle, permessi revocabili e messaggi | Approvata per delega, da rivedere |
| [0011](0011-avvio-e-servizi.md) | Avvio di programmi e gestore dei servizi | Approvata per delega, da rivedere |
| [0012](0012-dispositivi-e-driver.md) | Dispositivi e driver | Approvata per delega, da rivedere |
| [0013](0013-gestore-dei-dispositivi.md) | Gestore dei dispositivi e dichiarazione dei driver | Approvata per delega, da rivedere |
| [0014](0014-isolamento-dei-dispositivi.md) | Isolamento della memoria dai dispositivi | Approvata per delega, da rivedere |
| [0015](0015-dispositivi-a-blocchi.md) | Dischi e protocollo a blocchi | Approvata per delega, da rivedere |
| [0016](0016-memoria-condivisa.md) | Memoria condivisa | Approvata per delega, da rivedere |
| [0017](0017-trasferimenti-dei-dischi.md) | Trasferimenti dei dischi | Approvata per delega, da rivedere |
| [0018](0018-filesystem.md) | Filesystem della prima versione | Approvata per delega, da rivedere |
| [0019](0019-servizio-dei-file.md) | Servizio dei file e permessi | Approvata per delega, da rivedere |
| [0020](0020-thread-dei-programmi.md) | Thread dei programmi | Approvata per delega, da rivedere |
| [0021](0021-flussi-programmi-e-data.md) | Flussi di byte, programmi da un file e data | Approvata per delega, da rivedere |
| [0022](0022-libreria-standard.md) | Libreria standard di Rust | Approvata per delega, da rivedere |
| [0023](0023-parti-dei-dischi.md) | Parti dei dischi | Approvata per delega, da rivedere |
| [0024](0024-gestore-dei-volumi.md) | Gestore dei volumi | Approvata per delega, da rivedere |
| [0025](0025-programma-iniziale.md) | Programma iniziale | Approvata per delega, da rivedere |
| [0026](0026-servizi-con-dipendenze.md) | Servizi con dipendenze e avvio su richiesta | Approvata per delega, da rivedere |
| [0027](0027-servizi-sul-disco.md) | Servizi dichiarati sul disco | Approvata per delega, da rivedere |
| [0028](0028-registro-delle-operazioni.md) | Registro locale delle operazioni | Approvata per delega, da rivedere |
| [0029](0029-identita.md) | Utenti, accesso e sessioni | Approvata per delega, da rivedere |
| [0030](0030-permessi.md) | Permessi delle applicazioni | Approvata per delega, da rivedere |
| [0031](0031-segreti.md) | Segreti degli utenti | Approvata per delega, da rivedere |
| [0032](0032-limiti-delle-risorse.md) | Limiti delle risorse di processi e gruppi | Approvata per delega, da rivedere |
| [0033](0033-schede-di-rete.md) | Schede di rete | Approvata per delega, da rivedere |
| [0034](0034-protocolli-di-rete.md) | Libreria per i protocolli di rete | Approvata per delega, da rivedere |
| [0035](0035-collocazione-della-rete.md) | Collocazione dei protocolli di rete | Approvata per delega, da rivedere |
| [0036](0036-permesso-di-rete.md) | Permesso di rete | Approvata per delega, da rivedere |
| [0037](0037-rete-nella-libreria-standard.md) | Rete nella libreria standard di Rust | Approvata per delega, da rivedere |
| [0038](0038-nomi-di-rete.md) | Traduzione dei nomi e numeri imprevedibili | Approvata per delega, da rivedere |
| [0039](0039-connessioni-in-ingresso.md) | Connessioni in ingresso | Approvata per delega, da rivedere |
| [0040](0040-messaggi-udp.md) | Messaggi UDP | Approvata per delega, da rivedere |
| [0041](0041-ipv6.md) | IPv6 | Approvata per delega, da rivedere |
| [0042](0042-collegamenti-locali.md) | Collegamenti tra programmi dello stesso computer | Approvata per delega, da rivedere |
| [0043](0043-cavo-di-rete.md) | Cavo di rete scollegato e ricollegato | Approvata per delega, da rivedere |
| [0044](0044-rete-locale.md) | Permesso per la rete locale | Approvata per delega, da rivedere |
| [0045](0045-schede-audio.md) | Schede audio | Approvata per delega, da rivedere |
| [0046](0046-servizio-audio.md) | Servizio audio | Approvata per delega, da rivedere |
| [0047](0047-permessi-audio.md) | Audio delle applicazioni | Approvata per delega, da rivedere |
| [0048](0048-cambio-di-scheda-audio.md) | Cambio di scheda audio | Approvata per delega, da rivedere |
| [0049](0049-tempo-reale-per-l-audio.md) | Tempo reale per l'audio | Approvata per delega, da rivedere |
| [0050](0050-finestre.md) | Finestre e protocollo del servizio grafico | Scelte principali approvate, dettagli proposti |
| [0051](0051-effetti-audio.md) | Effetti audio | Approvata per delega, da rivedere |
| [0052](0052-registri-vettoriali.md) | Registri vettoriali nei programmi | Approvata per delega, da rivedere |
| [0053](0053-esecuzione-speculativa.md) | Difese dall'esecuzione speculativa | Approvata per delega, da rivedere |
| [0054](0054-memoria-condivisa-grande.md) | Memoria condivisa grande | Approvata per delega, da rivedere |
| [0055](0055-schermi.md) | Schermi | Approvata per delega, da rivedere |
| [0056](0056-schermo-del-firmware.md) | Schermo del firmware | Approvata per delega, da rivedere |
| [0057](0057-dispositivi-di-input.md) | Dispositivi di input | Approvata per delega, da rivedere |
| [0058](0058-disegno-su-nova-os.md) | Disegno dell'interfaccia su NOVA OS | Librerie approvate, dettagli proposti |
| [0059](0059-suoni-di-sistema.md) | Suoni di sistema | Piano approvato, dettagli proposti |
| [0060](0060-formato-dei-pacchetti.md) | Formato dei pacchetti | Approvata per delega, da rivedere |
| [0061](0061-installazione-dei-pacchetti.md) | Installazione dei pacchetti | Approvata per delega, da rivedere |
| [0062](0062-servizio-grafico.md) | Servizio grafico | Scelte principali approvate, dettagli proposti |
| [0063](0063-gestore-delle-applicazioni.md) | Gestore delle applicazioni | Approvata per delega, da rivedere |
| [0064](0064-archivi-di-pacchetti.md) | Archivi di pacchetti e aggiornamenti | Approvata per delega, da rivedere |
| [0065](0065-versioni-del-sistema.md) | Due versioni del sistema | Approvata per delega, da rivedere |
| [0066](0066-installazione-delle-versioni.md) | Installazione delle versioni del sistema | Approvata per delega, da rivedere |
| [0067](0067-programmi-linux.md) | Collocazione della compatibilità Linux | Approvata per delega, da rivedere |
| [0068](0068-processi-dei-programmi-linux.md) | File e processi dei programmi Linux | Approvata per delega, da rivedere |
| [0069](0069-thread-dei-programmi-linux.md) | Thread dei programmi Linux | Approvata per delega, da rivedere |
| [0070](0070-librerie-e-memoria-dei-programmi-linux.md) | Librerie dinamiche e memoria dei programmi Linux | Approvata per delega, da rivedere |
| [0071](0071-copia-dei-processi-linux.md) | Copia dei processi Linux | Approvata per delega, da rivedere |
| [0072](0072-segnali-dei-programmi-linux.md) | Segnali dei programmi Linux | Approvata per delega, da rivedere |
| [0073](0073-rete-dei-programmi-linux.md) | Rete dei programmi Linux | Approvata per delega, da rivedere |
| [0074](0074-applicazioni-linux.md) | Applicazioni per Linux nei pacchetti | Approvata per delega, da rivedere |
| [0075](0075-input-delle-finestre.md) | Input delle finestre | Tappa approvata, dettagli proposti |
| [0076](0076-riservatezza-e-guasti-delle-finestre.md) | Riservatezza e guasti delle finestre | Tappa approvata, dettagli scelti per delega, da rivedere |
| [0077](0077-copie-di-sicurezza.md) | Copie di sicurezza | Approvata per delega, da rivedere |
| [0078](0078-piano-di-installazione.md) | Piano di installazione | Approvata per delega, da rivedere |
| [0079](0079-installazione-su-disco.md) | Installazione su un disco | Approvata per delega, da rivedere |
| [0080](0080-volume-del-sistema-in-sola-lettura.md) | Volume del sistema in sola lettura | Approvata per delega, da rivedere |
| [0081](0081-riparazione.md) | Riparazione di un'installazione | Approvata per delega, da rivedere |
| [0082](0082-supporto-di-installazione.md) | Supporto di installazione e di recupero | Approvata per delega, da rivedere |
| [0083](0083-spegnimento.md) | Spegnimento del computer | Approvata per delega, da rivedere |
| [0084](0084-piu-schermi.md) | Più schermi | Tappa approvata, dettagli scelti per delega, da rivedere |
| [0085](0085-diagnostica-locale.md) | Diagnostica locale | Approvata per delega, da rivedere |
| [0086](0086-regole-delle-password.md) | Regole delle password di RustyVault | Approvata per delega, da rivedere |
| [0087](0087-gpu-manager.md) | NOVA GPU Manager iniziale | Tappa approvata, dettagli scelti per delega, da rivedere |
| [0088](0088-dischi-nvme.md) | Dischi NVMe | Approvata per delega, da rivedere |
| [0089](0089-motore-e-nome-del-browser.md) | Motore e nome del browser | Approvata |
| [0100](0100-componenti-nelle-finestre.md) | Componenti nelle finestre | Tappa approvata, dettagli da rivedere |
| [0101](0101-preferenze-dell-utente.md) | Preferenze dell'utente | Tappa approvata, dettagli da rivedere |
| [0102](0102-barra-dock-e-ripartenza.md) | Barra, dock e ripartenza della scrivania | Piano approvato, dettagli da rivedere |
| [0103](0103-launcher-e-uscita.md) | Launcher, applicazioni preferite e uscita | Piano approvato, dettagli da rivedere |
| [0104](0104-rustysettings-e-applicazioni-del-sistema.md) | RustySettings e applicazioni del sistema | Piano approvato, dettagli da rivedere |
| [0105](0105-trasparenza-delle-superfici.md) | Trasparenza di finestre e pannelli | Modalità approvate, dettagli da rivedere |
| [0106](0106-rustyfiles.md) | RustyFiles, copie e Cestino | Piano approvato, dettagli da rivedere |
| [0107](0107-notifiche.md) | Notifiche delle applicazioni e del sistema | Piano approvato, dettagli da rivedere |
| [0108](0108-controlli-rapidi.md) | Controlli rapidi | Piano approvato, dettagli da rivedere |
| [0109](0109-gesti-in-un-servizio.md) | Riconoscimento dei gesti in un servizio | Piano approvato, dettagli da rivedere |
| [0110](0110-tastiere-e-mouse-usb.md) | Tastiere e mouse USB | Approvata per delega, da rivedere |
| [0111](0111-dischi-usb.md) | Dischi USB | Approvata per delega, da rivedere |
| [0112](0112-dischi-sata.md) | Dischi SATA e interrupt MSI | Approvata per delega, da rivedere |
| [0113](0113-concentratori-usb.md) | Concentratori USB | Approvata per delega, da rivedere |
| [0114](0114-dischi-esterni.md) | Dischi esterni nelle sessioni | Approvata per delega, da rivedere |
| [0115](0115-copie-automatiche.md) | Copie di sicurezza automatiche | Approvata per delega, da rivedere |
| [0116](0116-exfat.md) | Lettura di exFAT | Approvata per delega, da rivedere |
| [0117](0117-installazione-da-usb.md) | Installazione da una chiavetta USB | Approvata per delega, da rivedere |
| [0118](0118-cambio-di-chiave.md) | Cambio della chiave di chi pubblica | Approvata per delega, da rivedere |
| [0119](0119-ricerca-delle-versioni.md) | Ricerca delle nuove versioni del sistema | Approvata per delega, da rivedere |
| [0120](0120-prove-con-dati-alterati.md) | Prove con dati alterati | Approvata per delega, da rivedere |
| [0121](0121-firewall.md) | Firewall: regole e reti pubbliche o private | Approvata per delega, da rivedere |
| [0122](0122-ntfs.md) | Lettura di NTFS | Approvata per delega, da rivedere |
| [0123](0123-scrittura-fat-exfat.md) | Scrittura su FAT ed exFAT | Approvata per delega, da rivedere |
| [0124](0124-preparazione-dei-dischi.md) | Preparazione dei dischi esterni | Approvata per delega, da rivedere |
| [0125](0125-nome-dei-volumi-e-modifiche-perse.md) | Nome dei dischi esterni e modifiche perse | Approvata per delega, da rivedere |
| [0126](0126-dischi-con-settori-grandi.md) | Dischi con settori da 4096 byte | Approvata per delega, da rivedere |
| [0127](0127-connessioni-cifrate.md) | Connessioni cifrate | Approvata per delega, da rivedere |
| [0128](0128-memoria-al-primo-uso.md) | Memoria occupata al primo uso | Approvata per delega, da rivedere |
| [0129](0129-istruzioni-avx.md) | Istruzioni AVX nei programmi | Approvata per delega, da rivedere |
| [0130](0130-gesti-scelti-dall-utente.md) | Gesti scelti dall'utente | Piano approvato, dettagli da rivedere |
| [0131](0131-edit-mode.md) | Edit Mode della scrivania | Piano approvato, dettagli da rivedere |
| [0132](0132-desktop-virtuali.md) | Desktop virtuali | Piano approvato, dettagli da rivedere |
| [0133](0133-panoramica.md) | Panoramica delle finestre | Piano approvato, dettagli da rivedere |
| [0134](0134-accesso-e-blocco.md) | Accesso e blocco dello schermo | Piano e 10 minuti approvati, altri dettagli da rivedere |
| [0135](0135-lettore-dello-schermo.md) | Lettore dello schermo | Piano approvato, dettagli da rivedere |
| [0136](0136-finestre-affiancate.md) | Finestre affiancate | Piano approvato, dettagli da rivedere |
| [0137](0137-animazioni.md) | Animazioni della scrivania | Piano approvato, dettagli da rivedere |
| [0138](0138-scrittura-sui-dischi-esterni.md) | RustyFiles scrive sui dischi esterni | Piano approvato, dettagli da rivedere |
| [0139](0139-anteprime-delle-immagini.md) | Anteprime delle immagini | Piano approvato, dettagli da rivedere |
| [0140](0140-pagina-dei-suoni.md) | Pagina dei suoni nelle Impostazioni | Piano approvato, dettagli da rivedere |
| [0141](0141-suoni-della-scrivania.md) | Suoni della scrivania e del Cestino | Piano approvato, dettagli da rivedere |
| [0142](0142-volumi-dei-suoni.md) | Volumi dei suoni di sistema | Approvata |
| [0150](0150-pagina-dell-account.md) | Pagina dell'account nelle Impostazioni | Piano approvato, dettagli da rivedere |
| [0151](0151-selezione-e-appunti-nei-campi.md) | Selezione del testo e appunti nei campi | Piano approvato, dettagli da rivedere |
| [0152](0152-pagina-della-rete.md) | Pagina della rete nelle Impostazioni | Piano approvato, dettagli da rivedere |
| [0153](0153-archivi-in-rustyfiles.md) | Archivi compressi in RustyFiles | Piano approvato, dettagli da rivedere |
| [0154](0154-rustymonitor.md) | RustyMonitor e misura dei programmi | Piano approvato, dettagli da rivedere |
| [0155](0155-animazioni-di-chiusura.md) | Animazioni di chiusura e del cambio di desktop | Piano approvato, dettagli da rivedere |
| [0156](0156-domanda-sui-permessi.md) | Domanda sui permessi al primo avvio | Piano approvato, dettagli da rivedere |
| [0157](0157-scorciatoie-scelte-dall-utente.md) | Scorciatoie scelte dall'utente | Piano approvato, dettagli da rivedere |
| [0158](0158-fuso-orario.md) | Fuso orario di ogni utente | Presa durante la delega della notte, da rivedere |
| [0159](0159-rustyterminal.md) | RustyTerminal, finestra dei programmi da riga di comando | Presa durante la delega della notte, da rivedere |
| [0170](0170-ingrandimento.md) | Ingrandimento di tutto lo schermo scelto dall'utente | Presa durante la delega della notte, da rivedere |
| [0171](0171-spegnimento-dello-schermo.md) | Spegnimento dello schermo quando nessuno usa il computer | Presa durante la delega della notte, da rivedere; 15 minuti approvati |
| [0172](0172-voce-italiana.md) | Voce italiana del lettore dello schermo | Libreria approvata, dettagli da rivedere |
| [0173](0173-finestre-ridotte-a-icona.md) | Finestre ridotte a icona | Presa durante la delega del 27 dicembre, da rivedere |
| [0174](0174-parti-nascoste-della-scrivania.md) | Parti nascoste della scrivania, in Edit Mode | Presa durante la delega del 27 dicembre, da rivedere |
| [0175](0175-clic-sul-titolo.md) | Clic sul titolo delle finestre a scelta | Presa durante la delega del 27 dicembre, da rivedere |
| [0176](0176-rustyshot.md) | RustyShot, immagini dello schermo | Presa durante la delega del 27 dicembre, da rivedere |
| [0177](0177-data-e-ora.md) | Data e ora regolabili | Presa durante la delega del 27 dicembre, da rivedere |
| [0178](0178-profili-salvati.md) | Profili di interazione salvati | Presa durante la delega del 27 dicembre, da rivedere |
| [0179](0179-pressione-prolungata.md) | Pressione prolungata a scelta | Presa durante la delega del 27 dicembre, da rivedere |
| [0200](0200-disposizione-della-tastiera.md) | Tastiera italiana o americana | Presa durante la delega del 27 dicembre, da rivedere |
| [0201](0201-velocita-del-puntatore.md) | Velocità del puntatore | Presa durante la delega del 27 dicembre, da rivedere |
| [0202](0202-gradi-della-pressione.md) | Gradi della pressione prolungata | Presa durante la delega del 27 dicembre, da rivedere |
| [0203](0203-ordine-delle-parti.md) | Ordine delle parti della scrivania | Presa durante la delega del 27 dicembre, da rivedere |
| [0204](0204-altre-tastiere-e-tasti-morti.md) | Altre tastiere e tasti morti | Presa durante la delega del 27 dicembre, da rivedere |
| [0205](0205-finestra-per-scegliere-un-file.md) | Finestra di sistema per scegliere un file | Finestra approvata il 27 dicembre 2026, dettagli da rivedere |
| [0206](0206-salvare-dove-vuole-l-utente.md) | Salvare un file dove vuole l'utente | Presa durante la delega del 27 dicembre, da rivedere |
| [0207](0207-anello-della-pressione.md) | Anello della pressione prolungata | Presa durante la delega del 27 dicembre, da rivedere |
| [0208](0208-posizione-della-barra.md) | Posizione della barra | Presa durante la delega del 27 dicembre, da rivedere |
| [0209](0209-pagina-delle-copie.md) | Pagina delle copie di sicurezza | Da approvare |
| [0210](0210-memoria-delle-applicazioni.md) | Memoria delle applicazioni occupata solo quando serve | Da approvare |
| [0211](0211-rustydisks.md) | RustyDisks, la finestra che ripara i dischi esterni | Piano approvato, dettagli da rivedere |
| [0212](0212-rustyphotos.md) | RustyPhotos, la finestra che mostra le immagini | Applicazione approvata, dettagli da rivedere |
| [0213](0213-gesti-per-applicazione.md) | Gesti diversi in una sola applicazione | Presa per delega, da rivedere |
| [0214](0214-un-file-dalle-copie.md) | Un solo file dalle copie di sicurezza | Presa per delega, da rivedere |
| [0215](0215-installazione-guidata.md) | Programma grafico di installazione | Presa per delega, da rivedere |
| [0216](0216-riparazione-guidata.md) | Programma grafico di riparazione | Presa per delega, da rivedere |
| [0217](0217-pagina-vpn.md) | Le VPN nelle Impostazioni e nei Controlli rapidi | Presa per delega, da rivedere; «Chi» approvato |
| [0218](0218-pagina-aggiornamenti.md) | Nuove versioni del sistema installate da un file | Presa per delega, da rivedere |
| [0240](0240-documenti-copiati-dal-supporto.md) | Documenti copiati dal supporto di installazione | Presa per delega, da rivedere |
| [0241](0241-applicazioni-da-un-file.md) | Applicazioni installate, aggiornate e rimosse dalle Impostazioni | Presa per delega, da rivedere |
| [0242](0242-voce-sul-supporto.md) | Voce del lettore dello schermo sul supporto di installazione | Presa per delega, da rivedere |
| [0243](0243-rustysecurity.md) | RustySecurity e lettura del registro delle operazioni | Presa per delega, da rivedere; «Chi legge» approvato |
| [0244](0244-finestra-per-allungare.md) | Finestra per allungare un volume | Presa per delega, da rivedere |
| [0245](0245-finestra-per-dividere.md) | Finestra per dividere un disco in volumi | Presa per delega, da rivedere |
| [0246](0246-greco-e-cirillico.md) | Greco, cirillico e lettere dell'Europa centrale | Presa per delega, da rivedere |
| [0247](0247-nome-di-un-volume.md) | Nome di un volume nuovo | Presa per delega, da rivedere |
| [0248](0248-impostazioni-nel-launcher.md) | Singole impostazioni nella ricerca del launcher | Presa per delega, da rivedere |
| [0249](0249-una-parte-dello-schermo.md) | RustyShot conserva una parte dello schermo | Presa per delega, da rivedere |
| [0250](0250-ebraico-e-arabo.md) | Ebraico, arabo e scrittura da destra a sinistra | Presa per delega, da rivedere |
| [0251](0251-shell.md) | Shell di NOVA OS | Piano approvato; tappe realizzate, da rivedere |
| [0252](0252-caratteri-cjk.md) | Caratteri cinesi, giapponesi e coreani | Piano approvato; prime tre tappe realizzate, scelte di seconda e terza da rivedere |
| [0219](0219-pagina-delle-schede.md) | Finestre per autorizzare le schede | Approvata; dettagli per delega, da rivedere |
| [0160](0160-avvio-da-chiavetta.md) | Avvio del sistema da una chiavetta | Approvata per delega, da rivedere |
| [0161](0161-terminale.md) | Terminale per i programmi da riga di comando | Approvata per delega, da rivedere |
| [0162](0162-interruzione-dei-programmi.md) | Interruzione di un programma tradotto che calcola | Approvata per delega, da rivedere |
| [0163](0163-schermo-del-terminale.md) | Schermo del terminale | Approvata per delega, da rivedere |
| [0164](0164-creazione-della-chiavetta.md) | Creazione della chiavetta avviabile | Approvata per delega, da rivedere |
| [0165](0165-isolamento-amd.md) | Isolamento dei dispositivi sui computer AMD | Approvata per delega, da rivedere |
| [0166](0166-piu-unita-e-aree-riservate.md) | Più unità di isolamento e aree riservate dal firmware | Approvata per delega, da rivedere |
| [0167](0167-controllo-delle-librerie.md) | Controllo delle librerie esterne | Approvata per delega, da rivedere |
| [0168](0168-versioni-riproducibili.md) | Versioni riproducibili | Approvata per delega, da rivedere |
| [0169](0169-controllo-ext4.md) | Controllo e riparazione di ext4 | Approvata per delega, da rivedere |
| [0181](0181-schede-di-rete-intel.md) | Prime schede di rete fisiche | Approvata per delega, da rivedere |
| [0183](0183-schede-audio-hda.md) | Schede audio Intel HDA | Approvata per delega, da rivedere |
| [0184](0184-cuffie-e-casse-usb.md) | Cuffie, casse e microfoni USB | Approvata per delega, da rivedere |
| [0187](0187-scelta-del-dispositivo-audio.md) | Scelta del dispositivo audio | Approvata per delega, da rivedere |
| [0188](0188-suono-dei-programmi-linux.md) | Suono dei programmi per Linux | Approvata per delega, da rivedere |
| [0189](0189-volumi-di-un-disco-esterno.md) | Volumi di un disco esterno | Approvata per delega, da rivedere |
| [0190](0190-rete-a-computer-acceso.md) | Schede di rete collegate e tolte a computer acceso | Approvata per delega, da rivedere |
| [0191](0191-dischi-a-computer-acceso.md) | Dischi interni collegati a computer acceso | Approvata per delega, da rivedere |
| [0192](0192-suono-linux-alsa.md) | Interfaccia ALSA per i programmi per Linux | Approvata per delega, da rivedere |
| [0193](0193-riparazione-che-elimina.md) | Riparazione che elimina le parti irrecuperabili | Approvata, realizzata in parte |
| [0194](0194-autorizzazione-thunderbolt.md) | Autorizzazione delle periferiche Thunderbolt | Approvata, realizzata in parte |
| [0195](0195-vpn-wireguard.md) | WireGuard come protocollo VPN iniziale | Approvata, realizzata in parte |
| [0196](0196-servizio-di-riparazione.md) | Servizio che ripara i dischi esterni | Approvata |
| [0197](0197-protocollo-wireguard.md) | Libreria e protocollo per la VPN | Approvata; dettagli per delega, da rivedere |
| [0198](0198-servizio-vpn.md) | Servizio della VPN e traffico fermo in caso di caduta | Approvata; dettagli per delega, da rivedere |
| [0199](0199-chiavi-e-conferme-vpn.md) | Chiavi della VPN e conferma dell'amministratore | Approvata; dettagli per delega, da rivedere; chi collega ed elimina approvato |
| [0220](0220-schede-in-attesa.md) | Schede ferme fino all'autorizzazione | Approvata; dettagli per delega, da rivedere |
| [0221](0221-schede-ricordate-e-revoca.md) | Schede ricordate e revoca | Approvata; dettagli per delega, da rivedere |
| [0222](0222-kit-per-le-applicazioni.md) | Kit per scrivere applicazioni | Approvata per delega, da rivedere |
| [0223](0223-volumi-ext4-piu-lunghi.md) | Volumi ext4 che si allungano | Approvata per delega, da rivedere |
| [0224](0224-suono-per-le-applicazioni.md) | Suono per chi scrive applicazioni | Approvata per delega, da rivedere |
| [0225](0225-rustystore.md) | RustyStore e archivi scelti dall'utente | Presa per delega, da rivedere |
| [0226](0226-archivi-con-https.md) | Archivi con connessioni cifrate | Presa per delega, da rivedere |
| [0227](0227-appunti-e-schermo-per-le-applicazioni.md) | Appunti e schermo per chi scrive applicazioni | Approvata per delega, da rivedere |
| [0228](0228-servizi-ritrovati.md) | Servizi ritrovati dopo un'interruzione | Approvata per delega, da rivedere |
| [0229](0229-servo-in-nova-os.md) | Servo in NOVA OS | Approvata; il porting nativo richiede un'altra approvazione |
| [0230](0230-rustyvault.md) | RustyVault: archivio cifrato e finestra | Presa per delega, da rivedere; la cifratura attende un esperto |
| [0231](0231-finestre-dei-programmi-linux.md) | Finestre dei programmi per Linux | Presa per delega, da rivedere |
| [0232](0232-pulseaudio-per-i-programmi-linux.md) | PulseAudio per i programmi Linux | Presa per delega, da rivedere |
| [0233](0233-blocchi-sui-file.md) | Blocchi sui file tra programmi | Presa per delega, da rivedere |
| [0234](0234-scaricamento-da-github.md) | Aggiornamenti da GitHub Releases | Approvata; dettagli da rivedere |
| [0235](0235-ricerca-giornaliera.md) | Ricerca giornaliera delle nuove versioni | Approvata; dettagli da rivedere |
| [0236](0236-motore-di-nova-browser.md) | Motore di NOVA Browser in un processo isolato | Approvata; dettagli da rivedere |
| [0237](0237-finestra-di-nova-browser.md) | Finestra di NOVA Browser | Approvata; dettagli da rivedere |
| [0238](0238-siti-veri.md) | Siti veri in NOVA Browser | Approvata; dettagli da rivedere |
| [0239](0239-memoria-e-resa-di-nova-browser.md) | Memoria e resa delle pagine in NOVA Browser | Approvata per delega; dettagli da rivedere |
| [0253](0253-domanda-e-avviso-sulle-nuove-versioni.md) | Domanda, scelta e avviso sulle nuove versioni | Approvata; dettagli da rivedere |
| [0254](0254-ingrandimento-del-dock.md) | Le icone del dock crescono al passaggio del puntatore | Approvata; dettagli da rivedere |
| [0255](0255-anteprime-dal-dock.md) | Anteprime delle finestre dal dock | Approvata; dettagli da rivedere |
| [0260](0260-ricerca-sopra-alle-finestre.md) | Ricerca sopra a ogni finestra | Approvata; dettagli da rivedere |
| [0261](0261-documenti-nella-ricerca.md) | Documenti per nome nella ricerca | Approvata; dettagli da rivedere |
| [0262](0262-ricerca-da-una-finestra-di-windows.md) | Scorciatoie della ricerca, anche dentro Windows | Approvata |
| [0265](0265-dock-in-tre-parti.md) | Dock in tre parti, con applicazioni, finestre ridotte e Cestino | Approvata la prima tappa; dettagli da rivedere |
| [0266](0266-applicazioni-trascinate-nel-dock.md) | Applicazioni trascinate nel dock e fuori | Approvata; dettagli da rivedere |
| [0267](0267-trascinare-dalle-finestre.md) | Trascinare da RustyFiles e RustyStore al dock e al Cestino | Approvata; dettagli da rivedere |
| [0268](0268-schermo-intero.md) | Finestre a schermo intero, con barra e dock che tornano dal bordo | Richiesta da Il Señor; dettagli da rivedere |
| [0269](0269-anteprime-chiuse-e-dalla-tastiera.md) | Finestre chiuse dalle anteprime, e anteprime dalla tastiera | Sviluppata con la delega del 29 dicembre; dettagli da rivedere |
| [0270](0270-pulsanti-delle-finestre.md) | I pulsanti delle finestre sono sfere di vetro, a sinistra o a destra | Approvata; dettagli da rivedere |
| [0275](0275-voce-naturale.md) | Voce naturale del lettore dello schermo | Voce approvata, dettagli da rivedere |
| [0276](0276-messaggi-del-kernel-sullo-schermo.md) | Messaggi del kernel sullo schermo | Approvata per delega, da rivedere |
| [0277](0277-tastiera-e-touchpad-ps2.md) | Tastiera e touchpad PS/2 | Approvata per delega, da rivedere |
| [0278](0278-porte-usb-2-senza-controller-3.md) | Porte USB dei computer senza controller 3.0 | Approvata per delega, da rivedere |
| [0279](0279-wifi-wpa3.md) | Wi-Fi: WPA3 e messaggi di controllo protetti | Da rivedere |
| [0280](0280-avvio-protetto.md) | Avvio protetto con Secure Boot, in prova in QEMU | Presa per delega, da rivedere; chiave e caricatore definitivi restano aperti |
| [0281](0281-trascinamento-nei-programmi-linux.md) | Trascinamento dentro i programmi per Linux | Sviluppata con la delega del 29 dicembre, da rivedere |
| [0282](0282-data-e-ora-dalla-rete.md) | Data e ora dalla rete, solo con risposte firmate | Da rivedere |
| [0283](0283-nomi-cifrati.md) | Nomi cifrati con DNS su TLS, mai in chiaro se il server non risponde | Da rivedere |
| [0284](0284-shell-dal-vivo.md) | La shell di NOVA OS dal vivo in RustyTerminal | Presa per delega, da rivedere |
| [0285](0285-profili-di-sistema.md) | Profili di sistema Balanced, Performance ed Efficiency | Da rivedere |
| [0286](0286-sospensione-in-memoria.md) | Sospensione in memoria | Da rivedere |
| [0288](0288-avviso-di-memoria-quasi-piena.md) | Avviso del kernel quando la memoria sta finendo | Approvata |
| [0289](0289-applicazioni-che-liberano-memoria.md) | Applicazioni che liberano memoria quando sta finendo | Approvata |
| [0290](0290-schede-di-rete-realtek.md) | Schede di rete Realtek | Approvata per delega, da rivedere |
| [0291](0291-chiavetta-per-computer-senza-uefi.md) | Chiavetta avviabile dai computer senza UEFI | Approvata per delega, da rivedere |
| [0292](0292-numeri-casuali-senza-generatore.md) | Numeri casuali sui processori senza generatore | Approvata per delega, da rivedere anche con un esperto |
| [0293](0293-wifi-wpa2.md) | Wi-Fi: ricerca, collegamento e WPA2 | Da rivedere |
| [0294](0294-servizio-wifi.md) | Servizio Wi-Fi e scheda radio simulata | Da rivedere |
| [0295](0295-comandi-per-i-file.md) | Comandi propri per i file nella shell, invece di quelli di uutils | Presa per delega, da rivedere |
| [0296](0296-kernel-su-arm64.md) | Lo stesso kernel su ARM64: avvio, HAL e strumenti | Da rivedere |
| [0297](0297-memoria-e-processori-su-arm64.md) | Memoria, interrupt e più processori su ARM64 | Da rivedere |
| [0298](0298-stato-di-secure-boot.md) | Stato di Secure Boot nel sistema in funzione: attivo, spento o sconosciuto | Da rivedere |
| [0299](0299-orologio-rapido.md) | Orologio letto dal contatore del processore, controllato con quello ACPI | Approvata |
| [0300](0300-schede-e-impostazioni-del-browser.md) | Schede, impostazioni e notifiche dei siti in NOVA Browser | Approvata per delega, da rivedere |
| [0301](0301-resa-dei-siti.md) | Resa dei siti di oggi in NOVA Browser | Approvata per delega, da rivedere |
| [0302](0302-connessioni-dei-siti.md) | Più connessioni per i siti, richieste ripetute e fogli di stile annunciati | Approvata per delega, da rivedere |
| [0303](0303-preferiti.md) | Preferiti di NOVA Browser | Approvata per delega, da rivedere |
| [0304](0304-scaricare-i-file.md) | Scaricare i file dai siti | Approvata per delega, da rivedere |
| [0305](0305-uso-quotidiano-del-browser.md) | Ingrandire le pagine, nome del sito sempre visibile e server che cambiano connessione | Approvata per delega, da rivedere |
| [0306](0306-cercare-nella-pagina.md) | Cercare un testo nella pagina | Approvata per delega, da rivedere |
| [0307](0307-icone-da-altri-file.md) | Icone prese da un file o da un componente della pagina | Approvata per delega, da rivedere |
| [0308](0308-funzioni-mancanti.md) | Funzioni che i siti si aspettano e Servo non ha | Approvata per delega, da rivedere |
| [0309](0309-conservare-i-cookie.md) | Conservare i cookie dopo la chiusura del browser | Approvata, dettagli da rivedere |
| [0310](0310-programmi-linux-con-vulkan.md) | Programmi per Linux che disegnano con Vulkan | Piano approvato, dettagli da rivedere |
| [0311](0311-applicazioni-dalla-shell.md) | Applicazioni aperte dalla shell | Approvata |
| [0312](0312-reti-wifi-e-password.md) | Reti Wi-Fi nelle Impostazioni e password conservate | Da rivedere |
| [0313](0313-programmi-per-disegnare.md) | Conservare i programmi con cui il motore disegna | Approvata |
| [0314](0314-claude-code-nel-terminale.md) | Claude Code nel terminale | Piano approvato, dettagli da rivedere |
| [0315](0315-archivio-di-questo-computer.md) | Archivio di RustyStore solo su questo computer | Approvata, dettagli da rivedere |
| [0316](0316-driver-realtek-rtl8821ce.md) | Driver Wi-Fi per la Realtek RTL8821CE | Driver e programma della scheda approvati, dettagli da rivedere |
| [0317](0317-appunti-in-comune-con-il-computer.md) | Appunti in comune con il computer che ospita NOVA OS | Piano approvato, dettagli da rivedere |
| [0318](0318-incollare-nei-programmi-linux-e-nel-terminale.md) | Copiare e incollare nei programmi per Linux e nel terminale | Da rivedere |
| [0319](0319-cronologia-degli-appunti.md) | Cronologia degli appunti | Approvata, dettagli da rivedere |
| [0320](0320-annullare-nei-campi-di-testo.md) | Annullare nei campi di testo | Approvata, dettagli da rivedere |
| [0321](0321-scegliere-un-file-nei-programmi-linux.md) | Scegliere un file nei programmi per Linux | Da rivedere |
| [0322](0322-portale-per-scegliere-un-file.md) | Il portale di Linux per scegliere un file | Da rivedere |
| [0323](0323-programmi-che-collaborano.md) | Programmi che collaborano: messaggi con file, memoria e attese in comune | Da rivedere |
| [0324](0324-audio-e-video.md) | Audio e video in NOVA Browser | Prima tappa approvata, dettagli da rivedere |
| [0325](0325-film-a-tratti.md) | Film consegnati a tratti dai siti, come YouTube | Approvata, dettagli da rivedere |
| [0326](0326-file-osservati-sveglie-e-prese.md) | File osservati, sveglie, prese con un nome e scelta di una cartella per i programmi Linux | Da rivedere |
| [0327](0327-codice-in-comune-tra-i-processi.md) | Codice in comune tra i processi di un programma Linux | Da rivedere |
| [0328](0328-terminali-creati-dai-programmi-linux.md) | Terminali creati dai programmi Linux | Da rivedere |
| [0329](0329-webassembly.md) | WebAssembly nelle pagine, con un interprete in Rust | Approvata, dettagli da rivedere |
| [0330](0330-programmi-con-molti-thread.md) | Programmi con molti thread: limiti, ora e risvegli | Da rivedere |
| [0331](0331-volume-del-sistema-controllato.md) | Volume del sistema controllato mentre si legge, con impronte legate alla configurazione di avvio | Da rivedere |
| [0332](0332-file-che-sopravvivono-al-servizio.md) | File aperti che sopravvivono al servizio dei file, con canali e stato conservati da chi lo avvia | Da rivedere |
| [0333](0333-indirizzo-diverso-per-ogni-rete.md) | Un indirizzo diverso per ogni rete Wi-Fi | Da rivedere |
| [0334](0334-porte-usb-1.md) | Porte USB 1.1 con controller OHCI | Da rivedere |
| [0335](0335-suoni-piu-bassi-mentre-parla-il-lettore.md) | Suoni di sistema più bassi mentre parla il lettore dello schermo | Da rivedere |
| [0336](0336-rinuncia-ai-permessi.md) | Un processo può rinunciare per sempre ai propri permessi | Da rivedere |
| [0337](0337-recinto-dei-programmi-linux.md) | I programmi per Linux possono chiudere i propri processi in un recinto | Da rivedere |
| [0338](0338-brave.md) | Brave nella versione ufficiale per Linux | Da rivedere |
| [0339](0339-immagini-che-seguono-il-suono.md) | Le immagini di un film seguono il suono poco per volta | Da rivedere |
| [0340](0340-installazioni-insieme.md) | Più applicazioni si installano insieme | Da rivedere |
| [0341](0341-installare-senza-password.md) | Un amministratore può installare senza riscrivere la password | Da rivedere |
| [0342](0342-ai-locale.md) | Un modello linguistico locale, in un programma senza permessi | Da rivedere |
| [0343](0343-sistema-completo-su-arm64.md) | Sistema completo su ARM64 | Da rivedere |
| [0344](0344-isolamento-dei-dispositivi-su-arm64.md) | Isolamento dei dispositivi su ARM64 | Da rivedere |
| [0345](0345-programmi-linux-su-arm64.md) | Programmi per Linux su ARM64 | Da rivedere |
| [0346](0346-profili-gaming-creative-e-development.md) | Profili Gaming, Creative e Development | Da rivedere |
| [0347](0347-programmi-su-arm64.md) | Programmi isolati e difese dall'esecuzione speculativa su ARM64 | Da rivedere |
| [0348](0348-interrupt-dei-dispositivi-su-arm64.md) | Interrupt dei dispositivi su ARM64 | Da rivedere |
| [0349](0349-driver-su-arm64.md) | Driver su ARM64 | Da rivedere |
| [0351](0351-prove-su-un-computer-vero.md) | Prove su un computer vero dalla chiavetta, che contiene anche NOVA Browser | Da rivedere |
| [0352](0352-cronologia-del-browser.md) | Cronologia di NOVA Browser, cifrata, per 30 giorni | Da rivedere |
| [0353](0353-wifi-802-11n.md) | Wi-Fi: velocità di 802.11n, con i gruppi di messaggi rimessi in ordine dopo la decifratura | Da rivedere |
| [0354](0354-disco-cifrato-luks2.md) | Disco cifrato nel formato LUKS2 | Piano approvato, dettagli da rivedere |
| [0355](0355-chiave-del-disco-in-un-processo.md) | La chiave del disco in un processo a parte | Piano approvato, dettagli da rivedere |
| [0356](0356-pagine-gia-usate.md) | Le pagine già usate si riassegnano per prime | Da rivedere |
| [0357](0357-installazione-cifrata.md) | Installazione con i dati cifrati e frase all'accensione | Piano approvato, dettagli da rivedere |
| [0358](0358-consigli-con-regole-fisse.md) | Consigli su risorse e sicurezza con regole fisse | Da rivedere |
| [0359](0359-password-di-rustyvault-nel-browser.md) | Password di RustyVault in NOVA Browser, da una finestra di sistema e solo per lo stesso sito | Da rivedere |
| [0360](0360-nome-del-sito-nascosto.md) | Nome del sito nascosto a chi osserva la rete, se il sito lo permette | Da rivedere |
| [0361](0361-attese-del-disco-nei-programmi-linux.md) | Programmi Linux: un thread che aspetta il disco non ferma gli altri | Da rivedere |
| [0362](0362-installazione-senza-uefi.md) | Installazione sul disco dei computer senza UEFI: tutto il disco, una sola versione, niente aggiornamenti | Da rivedere |
| [0363](0363-servizi-delle-applicazioni.md) | Servizi scritti da chi sviluppa, usati dalle applicazioni che li richiedono | Da rivedere |
| [0364](0364-servizio-dei-file-piu-pronto.md) | Il servizio dei file serve solo chi chiede e ricorda ciò che ha appena letto | Da rivedere |
| [0370](0370-web-shield.md) | Web Shield: tracciatori fermati dal motore, avvisi su nomi, password e file ingannevoli | Da rivedere |
| [0371](0371-un-motore-per-ogni-sito.md) | Un motore isolato per ogni sito, con i soli cookie di quel sito | Da rivedere |
| [0372](0372-permessi-per-sito.md) | Permessi per sito: suono, altre schede, file, accesso ricordato | Da rivedere |
| [0373](0373-vscodium-italiano-git-estensioni.md) | VSCodium in italiano, con Git ed estensioni da un file | Da rivedere |
| [0374](0374-programmi-fino-a-10-mib.md) | Programmi fino a 10 MiB, con un avviso prima del limite | Da rivedere |
| [0380](0380-permessi-e-contesto-dell-ai.md) | L'AI legge solo ciò che l'utente permette, e per il tempo che sceglie | Da rivedere |
| [0381](0381-nova-assistant.md) | NOVA Assistant esegue solo ciò che scrive l'utente | Da rivedere |
| [0382](0382-riordino-delle-cartelle.md) | Un riordino sposta solo ciò che l'utente ha visto e confermato | Da rivedere |
| [0383](0383-ai-per-le-applicazioni.md) | Le applicazioni possono fare domande al modello locale, con un permesso | Da rivedere |
| [0384](0384-porte-usb-1-intel.md) | Porte USB 1.1 con controller UHCI: il kernel usa le porte al posto del driver | Da rivedere |
| [0385](0385-trascinamento-tra-applicazioni.md) | Testi e documenti trascinati tra applicazioni diverse, consegnati solo dopo il rilascio | Da rivedere |
| [0386](0386-zone-di-memoria-a-parti.md) | Zone di memoria grandi cambiate a parti, e tastiera con la precedenza | Da rivedere |
| [0390](0390-pacchetti-per-piu-processori.md) | Pacchetti per più processori | Da rivedere |
| [0391](0391-installazione-su-arm64.md) | Installazione, versioni e avvio protetto su ARM64 | Da rivedere |
| [0400](0400-cambio-della-frase-e-riparazione.md) | Cambio della frase del disco e riparazione dei documenti cifrati | Piano approvato, dettagli da rivedere |
| [0401](0401-certificati-revocati.md) | Certificati revocati, per i siti, gli archivi, l'ora dalla rete e i nomi cifrati | Da rivedere |
| [0402](0402-connessioni-con-computer-lontani.md) | Connessioni con computer lontani: memoria che cresce quando serve | Da rivedere |
