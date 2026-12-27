# NOVA OS — Master Specification & Development Plan

**Documento principale per la progettazione e l'avvio dello sviluppo di NOVA OS**  
**Versione:** 1.0  
**Data:** 24 dicembre 2026  
**Stato:** baseline progettuale approvata; implementazione non ancora iniziata  
**Linguaggio principale:** Rust  
**Architetture previste:** x86-64 e ARM64  
**Primo target:** desktop  
**Destinatario operativo:** Claude Code

> Questo documento consolida le decisioni e le discussioni progettuali disponibili finora. Non è una trascrizione verbatim della conversazione: è una specifica organizzata e operativa, pensata per essere utilizzata come riferimento di progetto. Le decisioni approvate sono separate dalle proposte e dalle questioni ancora aperte. Nessun componente descritto deve essere considerato già implementato.

---

# 0. Istruzioni per Claude Code

Leggere integralmente questo documento prima di modificare il repository.

## 0.1 Regole inderogabili

1. Non tentare di implementare l'intero sistema operativo in una singola operazione.
2. Procedere per milestone piccole, verificabili e documentate.
3. Distinguere sempre tra:
   - **DECISO:** decisione approvata;
   - **PROPOSTA:** soluzione raccomandata ma da confermare nei dettagli;
   - **DA DECIDERE:** questione tecnica ancora aperta.
4. Non inventare funzionalità, API, driver, compatibilità hardware o risultati di test.
5. Non dichiarare una funzionalità completata se esiste soltanto uno stub.
6. Gli stub sono ammessi solo se esplicitamente documentati e non devono essere presentati come funzionalità reali.
7. Prima di introdurre una dipendenza, verificarne manutenzione, licenza, compatibilità, sicurezza e adeguatezza, inclusa la compatibilità `no_std` quando necessaria.
8. Non copiare codice di altri sistemi operativi senza verificare licenze e obblighi applicabili.
9. Non implementare crittografia proprietaria. Usare primitive e librerie consolidate e revisionate.
10. L'AI non deve ottenere accesso diretto al kernel né potersi concedere privilegi.
11. Non eseguire operazioni distruttive su dischi, partizioni, firmware o dati senza richiesta esplicita e conferma chiara.
12. Non installare NOVA OS sulla macchina host durante le prime fasi. Usare immagini di test e macchine virtuali.
13. Mantenere il progetto compilabile a ogni milestone, quando tecnicamente possibile.
14. Aggiornare documentazione, test, README e decision log insieme al codice.
15. Non promettere compatibilità universale Linux o supporto a ogni componente hardware.
16. Non trasformare una proposta in una decisione approvata senza esplicita conferma.
17. Se una decisione tecnica ha conseguenze importanti o difficili da invertire, presentare alternative, vantaggi, svantaggi e raccomandazione prima di procedere.

## 0.2 Procedura per ogni milestone

**Prima di lavorare:**
- descrivere l'obiettivo;
- indicare i componenti coinvolti;
- elencare i file che si prevede di creare o modificare;
- identificare dipendenze e decisioni aperte;
- proporre una sequenza di implementazione;
- fermarsi per approvazione se sono necessarie decisioni architetturali sostanziali.

**Dopo il lavoro:**
- elencare file creati e modificati;
- riportare i comandi eseguiti;
- riportare test superati e falliti;
- dichiarare cosa è realmente funzionante;
- elencare stub, limiti e debito tecnico;
- indicare il prossimo passo consigliato.

## 0.3 Principio di veridicità

NOVA OS è al momento una progettazione. Non esistono ancora un kernel NOVA funzionante, un desktop NOVA, un browser NOVA, un Vault NOVA o driver NOVA implementati. La prima attività pratica dovrà creare un ambiente di sviluppo riproducibile e un primo percorso di boot dimostrabile.

---

# PARTE I — VISIONE, OBIETTIVI E PRINCIPI

# 1. Visione di NOVA OS

NOVA OS è un nuovo sistema operativo desktop, progettato principalmente in Rust, con kernel ibrido modulare, supporto previsto per x86-64 e ARM64, interfaccia grafica originale e livello di compatibilità Linux.

Non deve essere una semplice distribuzione Linux con un tema differente. Deve avere una propria architettura, servizi di sistema, API, ambiente desktop, SDK, sistema di pacchetti e identità visiva.

La visione è combinare:
- esperienza desktop premium, moderna e coerente;
- flessibilità e ampiezza dell'ecosistema Linux;
- sicurezza e isolamento moderni;
- prestazioni e gestione intelligente delle risorse;
- semplicità per gli utenti non tecnici;
- strumenti utili a sviluppatori e utenti avanzati;
- privacy e controllo dei dati personali.

## 1.1 Obiettivi principali

1. Creare un sistema operativo desktop originale.
2. Usare Rust come linguaggio principale.
3. Progettare un kernel ibrido e modulare.
4. Supportare x86-64 e ARM64.
5. Fornire un ambiente grafico nativo e moderno.
6. Supportare applicazioni NOVA native e, progressivamente, applicazioni Linux.
7. Progettare sicurezza e privacy come proprietà strutturali.
8. Integrare funzionalità AI senza concedere loro autorità privilegiata.
9. Offrire aggiornamenti atomici e possibilità di rollback.
10. Costruire un ecosistema di applicazioni ufficiali.

## 1.2 Principi non negoziabili

- **Rust-first:** Rust è il linguaggio principale per kernel, servizi e applicazioni native. Assembly è ammesso per boot e operazioni specifiche dell'architettura.
- **Sicurezza per progettazione:** isolamento, privilegi minimi, capability, verifica degli aggiornamenti e test di sicurezza.
- **Privacy-first:** telemetria automatica disattivata; nessun account o cloud obbligatorio per le funzioni principali.
- **Modularità:** servizi separati e interfacce esplicite.
- **Prestazioni misurabili:** le ottimizzazioni devono essere supportate da benchmark.
- **Compatibilità progressiva:** la compatibilità Linux deve essere costruita per livelli e verificata.
- **Controllo umano:** l'AI può analizzare e consigliare; le azioni privilegiate restano sotto policy deterministiche e autorizzazione.
- **Trasparenza:** indicare sempre limiti, stato di implementazione e hardware effettivamente supportato.
- **Affidabilità prima delle funzioni:** stabilità, recupero e integrità dei dati hanno priorità rispetto agli effetti visivi.
- **Accessibilità:** deve essere integrata nel toolkit e nel desktop fin dall'inizio.

## 1.3 Identità visiva

Direzione approvata:
- moderna, premium, pulita ed elegante;
- originale, non copia di Windows, macOS o GNOME;
- blur e glass discreti;
- angoli morbidi e animazioni fluide;
- icone coerenti;
- tipografia leggibile;
- temi chiaro, scuro e automatico;
- personalizzazione avanzata ma comprensibile;
- layout orientato alla produttività.

L'estetica non deve compromettere leggibilità, accessibilità, prestazioni o autonomia energetica.

---

# PARTE II — DECISIONI APPROVATE

# 2. Registro delle decisioni

| Area | Decisione approvata |
|---|---|
| Nome | NOVA OS |
| Linguaggio principale | Rust |
| Architetture | x86-64 e ARM64 |
| Primo target | Desktop |
| Kernel | Ibrido, modulare |
| Scheduler | Hybrid/adattivo, con policy deterministiche |
| Driver | Modello misto kernel-space e user-space, con Driver Framework e Device Manager NOVA |
| Compatibilità | Linux Compatibility Layer |
| Pacchetti | NOVA nativi + applicazioni/pacchetti Linux compatibili |
| Filesystem | Filesystem moderno; usare inizialmente una base esistente, non crearne uno proprietario |
| Storage API | Architettura NOVA Storage astratta rispetto al filesystem fisico |
| Boot | UEFI e soluzione di boot esistente inizialmente |
| Boot Manager | NOVA Boot Manager proprietario in una fase successiva |
| Aggiornamenti | Atomici, con rollback |
| UI | Toolkit NOVA nativo in Rust; Graphics Server e Compositor in user-space |
| AI | Integrata nell'esperienza, con limiti e controlli |
| Sicurezza | Difesa a più livelli; processi isolati, capability e sandbox con permessi revocabili |
| Browser | NOVA Browser |
| Privacy browser | Local-first, telemetria OFF per default, sync OFF |
| Vault | NOVA Vault locale e cifrato |
| Backup Vault | Automatico, cifrato, su supporto esterno selezionato |
| Cloud | Non obbligatorio; nessuna dipendenza cloud per il funzionamento base |
| GPU | Architettura e gestione NOVA; riuso selettivo di driver/backend maturi; accelerazione progressiva e fallback software |\n| Rendering | `wgpu` candidato principale da validare; backend Vulkan/OpenGL secondo disponibilità e necessità |\n| Processi | Spazi di indirizzamento isolati e capability; dettagli ABI da specificare |\n| Sviluppo iniziale | Rust + QEMU, x86-64 prima, poi hardware reale e ARM64 |
| Metodo | Milestone incrementali con test |

## 2.1 Cosa è approvato e cosa no

Le scelte della tabella sono approvate ad alto livello. Non significa che ogni dettaglio di implementazione sia già stato deciso.

In particolare:
- il filesystem concreto non è ancora scelto;
- la soluzione di boot iniziale dovrà essere selezionata e verificata;
- la struttura esatta del kernel e le system call sono da specificare;
- il protocollo IPC è da specificare;
- il modello di processo e memoria è da specificare;
- i driver e l'hardware di riferimento sono da selezionare;
- l'ABI Linux supportata inizialmente è da definire;
- il backend grafico definitivo e la versione di `wgpu` da adottare sono da validare;\n- il driver GPU e i chipset prioritari sono da selezionare;\n- il confine preciso tra GPU Manager, kernel driver e user-space driver richiede prototipi e misurazioni;\n- il protocollo IPC, la capability ABI e il modello dei processi richiedono specifiche tecniche;\n- il supporto IOMMU/DMA dipende dalla piattaforma e deve prevedere fallback sicuri;
- il runtime e i modelli AI sono da selezionare.

---

# PARTE III — ARCHITETTURA GENERALE

# 3. Architettura a livelli

Architettura logica prevista:

1. Hardware: x86-64 e ARM64.
2. Boot e HAL: inizializzazione specifica della piattaforma, interrupt, CPU, MMU e dispositivi.
3. NOVA Hybrid Kernel: processi, thread, memoria, scheduler, IPC, sicurezza e I/O essenziale.
4. Runtime e API di sistema: API NOVA, runtime nativo, Linux Compatibility Layer e sandbox.
5. Servizi di sistema: rete, storage, aggiornamenti, pacchetti, sicurezza, risorse, AI.
6. Graphics stack: renderer, compositor, window manager e toolkit UI.
7. NOVA Desktop Shell e applicazioni.

## 3.1 Regola dei confini

Ogni livello deve comunicare attraverso interfacce documentate. Evitare dipendenze circolari e accessi diretti non controllati tra componenti.

## 3.2 Diagramma logico

```text
+------------------------------------------------------+
|                  NOVA Desktop Shell                  |
| Launcher | Dock | Workspaces | Notifications | Apps |
+------------------------------------------------------+
|     NOVA UI Toolkit | Window Manager | Compositor    |
+------------------------------------------------------+
| NOVA Apps | NOVA Runtime | Linux Compatibility Layer |
+------------------------------------------------------+
| System Services: Storage, Network, Security, Updates |
| Packages, Resource Manager, AI, Vault, Browser       |
+------------------------------------------------------+
|             NOVA Hybrid Kernel                       |
| Scheduler | Memory | Process | IPC | Security | I/O  |
+------------------------------------------------------+
|        HAL / Boot / Architecture-specific code       |
+------------------------------------------------------+
|                 x86-64 / ARM64 Hardware              |
+------------------------------------------------------+
```

# 4. Hardware e architetture

**DECISO:** supportare x86-64 e ARM64; primo target desktop.

## 4.1 x86-64

Considerare:
- UEFI;
- ACPI ove disponibile;
- Intel e AMD;
- PCI/PCIe;
- NVMe/SATA;
- USB;
- GPU;
- rete;
- audio;
- timer e interrupt.

## 4.2 ARM64

Considerare:
- firmware e boot specifici della piattaforma;
- ACPI o Device Tree secondo il dispositivo;
- MMU e interrupt ARM64;
- SoC e periferiche specifiche;
- differenze tra piattaforme desktop e single-board computer.

## 4.3 HAL

La Hardware Abstraction Layer deve separare codice comune da codice specifico della CPU/piattaforma.

Possibili moduli:
- `nova-hal`;
- `nova-hal-x86_64`;
- `nova-hal-aarch64`.

Il supporto a due architetture non implica supporto automatico a ogni PC, scheda madre, SoC, GPU o periferica. Creare una matrice hardware ufficiale e mantenerla aggiornata.

---

# PARTE IV — KERNEL

# 5. NOVA Hybrid Kernel

**DECISO:** kernel ibrido e modulare.

Il kernel deve combinare:
- un nucleo privilegiato il più piccolo possibile senza compromettere requisiti tecnici;
- componenti privilegiati necessari a prestazioni, interrupt e gestione hardware;
- servizi isolati in user-space quando possibile;
- IPC controllato tra componenti.

## 5.1 Componenti previsti

- Kernel Core;
- Scheduler;
- Memory Manager;
- Process Manager;
- Thread Manager;
- Interrupt Manager;
- IPC;
- System Call Interface;
- I/O Manager;
- Driver Framework;
- Security Core;
- HAL.

Nomi di moduli proposti:
- `nova-kernel`;
- `nova-scheduler`;
- `nova-memory`;
- `nova-process`;
- `nova-ipc`;
- `nova-interrupts`;
- `nova-security-core`;
- `nova-hal-x86_64`;
- `nova-hal-aarch64`.

## 5.2 Confini kernel/user-space

Regola progettuale:
- nel kernel rimangono le funzioni che richiedono privilegi, controllo hardware, bassa latenza o accesso diretto a risorse fondamentali;
- in user-space vanno servizi e driver isolabili e riavviabili, quando possibile;
- ogni servizio deve avere capability minime;
- le interfacce devono essere versionate e documentate.

Un servizio user-space che si arresta non dovrebbe, quando possibile, provocare il crash dell'intero sistema. I componenti kernel-space appartengono alla base fidata e richiedono test e revisione più rigorosi.

La collocazione precisa di ciascun sottosistema deve essere documentata in una tabella con motivazione, requisiti prestazionali e modello di guasto.

# 6. Modello di processi e thread

**APPROVATO A LIVELLO ARCHITETTURALE:** processi isolati con spazi di indirizzamento separati, capability, sandbox e limiti di risorse. L'ABI e i dettagli di implementazione restano da specificare.

## 6.1 Processo e thread

- Un processo è il contenitore di sicurezza e risorse: address space, handle, capability, identità, limiti e stato.
- Un thread è un flusso di esecuzione schedulabile appartenente a un processo.
- I thread dello stesso processo condividono lo spazio di indirizzamento e le risorse esplicitamente condivise del processo.
- Thread e processi non devono poter accedere a memoria di altri processi senza mapping o trasferimento esplicito autorizzato.
- Il kernel mantiene il controllo su creazione, terminazione, scheduling e transizioni di privilegio.

## 6.2 Isolamento e memoria

- address space indipendente per ogni processo;
- pagine user/kernel con permessi distinti;
- mapping espliciti per memoria condivisa;
- stack separati per thread;
- protezione NX e altre mitigazioni supportate dall'architettura;
- randomizzazione dello spazio di indirizzamento quando praticabile;
- limiti per memoria virtuale, memoria residente, thread e handle;
- nessuna fiducia nei puntatori o nelle dimensioni fornite da processi user-space.

## 6.3 Identità e capability

Il modello combina identità e capability:
- utenti e gruppi definiscono proprietà e autorizzazioni di base;
- capability conferiscono accesso specifico a oggetti o servizi;
- le capability sono non falsificabili, limitabili e trasferibili solo tramite operazioni IPC autorizzate;
- il processo riceve soltanto le capability necessarie;
- la revoca è supportata tramite oggetti/lease o meccanismi equivalenti, da specificare;
- l'elevazione amministrativa non deve concedere automaticamente accesso illimitato a ogni risorsa.

Oggetti da proteggere: file e directory, socket, dispositivi, GPU, microfono, fotocamera, clipboard, acquisizione schermo, servizi di sistema e credenziali.

## 6.4 Sandbox e profili applicativi

Profili proposti:
- **System:** servizi essenziali, privilegi minimi e interfacce strettamente controllate.
- **Standard:** applicazioni native installate e verificate, capability dichiarate e concesse.
- **Restricted:** applicazioni esterne o non verificate, sandbox più restrittiva e accesso mediato alle risorse.

L'amministratore può autorizzare l'installazione di software esterno, ma l'installazione non disattiva automaticamente sandbox, firma/verifica o controlli di integrità.

## 6.5 IPC e handle

- gli oggetti kernel sono esposti tramite handle, non tramite puntatori kernel;
- ogni handle è associato a diritti specifici;
- IPC deve supportare autenticazione del mittente, trasferimento controllato di capability, timeout e limiti di risorse;
- messaggi e buffer devono avere dimensioni verificate;
- prevedere backpressure, cancellazione e gestione del peer terminato;
- versionare le interfacce dei servizi.

## 6.6 Compatibilità Linux

I processi Linux devono essere isolati come gli altri processi. Il runtime traduce le syscall Linux e mappa le risorse attraverso servizi NOVA e capability esplicite. Non deve esistere accesso diretto al kernel NOVA o ereditarietà automatica dei privilegi host.

## 6.7 Decisioni tecniche ancora aperte

- modello `fork`/`exec` o alternative e semantica di clone;
- ELF loader e ABI native;
- handle table e semantica dei file descriptor;
- segnali, eventi e job control;
- modello di debug, core dump e crash reporting;
- meccanismo concreto di revoca capability;
- limiti predefiniti e possibilità di configurazione;
- ABI e syscall per la compatibilità Linux.

Non implementare il modello prima di aver documentato gli invarianti di sicurezza e scritto test negativi per accessi non autorizzati.

# 7. Scheduler ibrido/adattivo

**DECISO:** scheduler hybrid.

Classi concettuali:
1. Critical;
2. Real-time / latency-sensitive;
3. Interactive / Foreground;
4. Background;
5. Idle.

Queste classi non definiscono ancora un algoritmo concreto.

## 7.1 Requisiti

- equità tra thread;
- prevenzione starvation;
- priorità e quote controllate;
- supporto multicore;
- CPU affinity;
- bilanciamento consapevole della topologia;
- supporto a CPU eterogenee big/little;
- latenza prevedibile per attività sensibili;
- diagnostica e metriche;
- limiti per processi e gruppi di processi;
- gestione energetica.

## 7.2 Attività da non sospendere arbitrariamente

- audio richiesto dall'utente;
- download esplicitamente richiesti;
- rendering;
- backup;
- elaborazioni lunghe avviate dall'utente;
- aggiornamenti e attività essenziali.

Il sistema può ridurre le risorse assegnate a processi inattivi, ma non deve interrompere arbitrariamente attività richieste dall'utente.

## 7.3 Profili utente

Profili previsti:
- Balanced (predefinito);
- Performance;
- Efficiency;
- Gaming;
- Creative;
- Development.

I profili devono rispettare vincoli di sicurezza e correttezza. Non possono trasformare una raccomandazione AI in un comando privilegiato.

## 7.4 Resource Manager

Architettura:
- AI Advisor: analizza e suggerisce;
- Deterministic Resource Policy Engine: valida policy e limiti;
- Kernel Resource Manager: applica i vincoli.

L'AI non modifica direttamente scheduler, registri privilegiati o policy kernel.

**PROPOSTA:** studiare EEVDF, CFS e altri scheduler come riferimenti. Non è stata approvata la copia di uno specifico algoritmo.

# 8. Memoria

Specifiche da progettare:
- allocazione memoria fisica;
- memoria virtuale;
- page tables;
- protezione e isolamento;
- kernel heap;
- user heap;
- copy-on-write, se utile;
- memory mapping;
- paging/swap;
- gestione OOM;
- memory accounting;
- DMA e memoria condivisa;
- supporto alle differenze x86-64/ARM64.

Ogni funzionalità deve essere implementata con test specifici e controlli di sicurezza. Non abilitare swap o overcommit senza un modello documentato.

# 9. IPC e system call

Da definire prima di stabilizzare ABI e servizi:
- IPC sincrono e asincrono;
- messaggi e code;
- memoria condivisa;
- handle;
- capability;
- timeout;
- cancellazione;
- versionamento;
- error model;
- system call ABI;
- compatibilità tra versioni.

L'IPC è fondamentale per kernel ibrido, driver user-space e servizi isolati.

---

# PARTE V — BOOT E AVVIO

# 10. Strategia di boot approvata

**DECISO:** iniziare con UEFI e una soluzione di boot esistente e consolidata. Progettare un protocollo di boot NOVA. Realizzare NOVA Boot Manager proprietario in una fase successiva.

Non scrivere subito un bootloader completo da zero: aumenterebbe il rischio e rallenterebbe il lavoro sul kernel.

## 10.1 Sequenza proposta

1. Firmware UEFI.
2. Caricamento del bootloader/loader scelto.
3. Verifica delle immagini e dei componenti secondo la configurazione di sicurezza.
4. Caricamento del kernel NOVA.
5. Passaggio delle informazioni di boot:
   - mappa memoria;
   - framebuffer, se disponibile;
   - informazioni firmware;
   - tabelle ACPI o Device Tree;
   - informazioni CPU;
   - moduli iniziali;
   - parametri di avvio.
6. Inizializzazione HAL.
7. Inizializzazione memoria e interrupt.
8. Avvio dei servizi essenziali.
9. Avvio graphics stack.
10. Avvio NOVA Desktop.

## 10.2 Protocollo di boot NOVA

Definire una struttura stabile, versionata e documentata. Evitare che il kernel dipenda da dettagli interni non garantiti del bootloader.

## 10.3 Secure Boot e recovery

Secure Boot, TPM e verifica della catena di avvio dipendono anche da firmware e hardware. Prevedere:
- modalità sviluppo;
- immagini di test;
- chiavi di sviluppo;
- immagini release firmate;
- gestione chiavi di produzione;
- recovery environment;
- protezione da rollback non autorizzato, con procedure di recupero legittime.

## 10.4 NOVA Boot Manager

In fase successiva potrà fornire:
- selezione deployment;
- selezione kernel;
- recovery;
- diagnostica;
- gestione avvio di prova;
- interfaccia coerente con NOVA.

---

# PARTE VI — DRIVER

# 11. NOVA Driver Framework

**DECISO:** modello misto kernel-space e user-space.

## 11.1 Categorie

- **Kernel-space:** componenti essenziali, interrupt, driver che richiedono privilegi o latenza molto bassa.
- **User-space:** driver isolabili e riavviabili, quando il modello tecnico lo consente.
- **Scelta per dispositivo:** la collocazione dipende da sicurezza, prestazioni, latenza e supporto hardware.

Non tutti i driver possono essere spostati in user-space senza compromessi.

## 11.2 Requisiti del framework

- identificazione dispositivi;
- API/ABI driver documentate;
- ciclo di vita;
- caricamento verificato;
- capability;
- IPC per driver user-space;
- timeout e gestione errori;
- riavvio controllato;
- logging/audit;
- DMA/IOMMU quando disponibili;
- gestione firmware e licenze;
- test su hardware virtuale e reale.

## 11.3 Ordine indicativo di sviluppo

1. Console virtuale, timer e interrupt.
2. Storage virtuale e dispositivi PCI.
3. Tastiera e mouse.
4. USB.
5. Storage NVMe.
6. Ethernet.
7. Audio.
8. GPU e accelerazione grafica.
9. Wi-Fi, Bluetooth e periferiche avanzate.

Questa è una priorità indicativa, non una promessa di supporto immediato.

## 11.4 GPU e hardware commerciale

Il supporto GPU è un rischio tecnico importante. Può richiedere firmware, documentazione, driver complessi e collaborazione con produttori. Non promettere accelerazione grafica universale nella prima versione.

## 11.5 Driver Framework e Device Manager — baseline approvata

NOVA avrà un Device Manager per enumerazione e identificazione dei dispositivi e un Driver Framework per binding, lifecycle, risorse, policy e recupero.

Ogni driver dovrà dichiarare, in un manifest verificabile:
- identificativi hardware, bus e classi di dispositivo;
- architetture e revisioni supportate;
- versione, dipendenze e provenienza;
- firmware richiesto e relativa licenza;
- modalità kernel-space/user-space;
- interrupt, DMA, I/O port o regioni MMIO richieste;
- capability e servizi necessari;
- procedure di init, stop, reset, suspend e resume;
- compatibilità ABI e versione del framework.

Il manifest non sostituisce la verifica del driver: le risorse effettive devono essere convalidate dal kernel/Device Manager e non fidarsi delle sole dichiarazioni del driver.

### Isolamento e recovery

- driver user-space con privilegi minimi, timeout e supervisione;
- riavvio controllato solo se il dispositivo e il suo stato consentono il recovery;
- protezione da restart loop;
- invalidazione degli handle dopo crash/reset;
- notifiche ai servizi/app che usavano il dispositivo;
- driver kernel-space sottoposti a review e test più rigorosi;
- firma e provenienza dei driver verificate secondo la policy di sistema.

### DMA e IOMMU

Usare IOMMU e domini DMA isolati quando la piattaforma li supporta. Limitare le regioni di memoria accessibili ai dispositivi, verificare dimensioni/allineamento dei buffer e gestire esplicitamente il fallback quando IOMMU non è disponibile. Non dichiarare equivalente il livello di protezione su hardware privo di IOMMU.

### Classificazione compatibilità

- **Tier 1 — Supportato:** driver integrato, mantenuto e testato su configurazioni dichiarate.
- **Tier 2 — Compatibile:** funzionalità principali disponibili, con limitazioni documentate.
- **Tier 3 — Sperimentale:** test parziali o supporto hardware limitato.
- **Tier 4 — Non supportato:** nessun driver utilizzabile.

La matrice pubblica deve riportare dispositivo, revisione, firmware, versione driver, funzioni testate e limiti. “Supportato” non deve significare soltanto “il driver compila”.

### Politica di riuso

Preferire driver e componenti esistenti quando licenza, provenienza, sicurezza, manutenzione e compatibilità lo consentono. Il riuso di un driver Linux non è automatico: può richiedere un layer di compatibilità, dipendenze dal kernel Linux o firmware con condizioni specifiche. Non inglobare codice senza audit di licenza e dipendenze.

---

# PARTE VII — STORAGE E FILESYSTEM

# 12. NOVA Storage

**DECISO:** non creare ora un filesystem proprietario. Progettare NOVA Storage con API astratte e selezionare una base esistente e matura per la prima versione.

## 12.1 Requisiti del filesystem

- journaling o meccanismo equivalente;
- recupero dopo crash e perdita di alimentazione;
- checksum e controllo integrità;
- snapshot;
- permessi;
- crittografia;
- TRIM per SSD;
- compressione opzionale;
- gestione file piccoli e grandi;
- quote;
- strumenti di controllo e riparazione;
- backup e restore;
- integrazione con aggiornamenti atomici.

## 12.2 Candidati da valutare

| Candidato | Punti interessanti | Aspetti da valutare |
|---|---|---|
| Btrfs | Snapshot, checksum, compressione | Complessità di integrazione e manutenzione |
| ZFS | Integrità e snapshot | Licenza, complessità e portabilità |
| ext4 | Maturità e semplicità | Funzioni avanzate meno integrate |
| Altri filesystem maturi | Possibili alternative | Licenza, supporto e integrazione |

Btrfs è un candidato da studiare, non una decisione finale. Non scegliere automaticamente un filesystem senza valutazione tecnica e legale.

## 12.3 NOVA Storage API

Separare:
- VFS;
- block layer;
- filesystem driver;
- volume manager;
- encryption layer;
- snapshot service;
- mount manager;
- storage diagnostics.

Le applicazioni e i servizi NOVA devono usare API di sistema, non dipendere direttamente da un filesystem specifico.

---

# PARTE VIII — RETE, CONNETTIVITÀ E COMUNICAZIONI

# 13. NOVA Networking

**STATO: area introdotta nella specifica; architettura dettagliata proposta, non ancora approvata a livello di implementazione.**

Il networking deve essere un sottosistema di prima classe. Non è sufficiente avere un driver Ethernet o una funzione generica `nova-network`: servono un percorso completo dal dispositivo fisico alle API usate dalle applicazioni, servizi di configurazione, sicurezza, diagnostica e test.

## 13.1 Obiettivi

- connettività cablata Ethernet;
- Wi-Fi con gestione reti, autenticazione e roaming, nei limiti dei driver disponibili;
- IPv4 e IPv6;
- TCP e UDP;
- DNS e risoluzione dei nomi;
- configurazione automatica e manuale degli indirizzi;
- routing e gestione delle interfacce;
- firewall e policy per applicazione;
- API socket per applicazioni native e Linux Compatibility Layer;
- diagnostica e strumenti da terminale e GUI;
- gestione di connessioni che cambiano stato, sospensione/ripresa e perdita temporanea del collegamento;
- supporto futuro per VPN, tethering, hotspot e reti avanzate.

## 13.2 Architettura logica proposta

Percorso di trasmissione e ricezione:

1. Applicazione o servizio apre una socket tramite API NOVA o API compatibile.
2. Network API / socket service verifica le capability e le policy.
3. Network stack gestisce TCP, UDP, ICMP, IPv4/IPv6 e i protocolli necessari.
4. IP routing seleziona l'interfaccia e il next hop.
5. Link layer gestisce Ethernet o il collegamento Wi-Fi.
6. Driver della scheda di rete invia o riceve i frame.
7. DMA, interrupt e code RX/TX sono gestiti tramite il Driver Framework e le astrazioni hardware.

La collocazione dello stack TCP/IP è **DA DECIDERE**. Valutare due opzioni:
- stack nel kernel per semplicità iniziale e prestazioni, con API rigorose e superficie di codice contenuta;
- stack o parti dello stack in un servizio user-space isolato, per migliorare isolamento e possibilità di riavvio, accettando costi IPC e complessità.

Proposta pragmatica: mantenere nel kernel solo il necessario per interrupt, DMA, gestione dei buffer e primitive protette; confrontare un network service user-space con una prima implementazione kernel-side misurando latenza, throughput, complessità e recupero dagli errori. Non fissare la collocazione prima dei prototipi.

## 13.3 Componenti funzionali

- **Network Device API:** interfaccia comune per schede Ethernet, Wi-Fi, dispositivi USB Ethernet e dispositivi virtuali.
- **Network Interface Manager:** enumerazione interfacce, stato link, MTU, indirizzi e statistiche.
- **Network Stack:** ARP, IPv4, ICMPv4, UDP, TCP, IPv6, ICMPv6 e Neighbor Discovery.
- **Address Configuration:** DHCPv4, SLAAC e DHCPv6 dove richiesto; indirizzi statici e gestione dei lease.
- **DNS Resolver:** DNS classico, cache con TTL, configurazione per interfaccia e gestione dei server ricevuti da DHCP/RA.
- **Routing Service:** tabella rotte, default gateway, metriche e selezione dell'interfaccia.
- **Socket API:** almeno stream e datagram, blocking/non-blocking, timeout e integrazione con polling/eventi.
- **Wi-Fi Manager:** scansione, associazione, autenticazione, memorizzazione protetta delle credenziali, riconnessione e roaming.
- **Network Policy / Firewall:** policy di ingresso/uscita, regole per app, profili rete pubblica/privata e logging controllato.
- **Network Diagnostics:** stato connessione, DNS, gateway, latenza, perdita pacchetti e diagnostica guidata.
- **Time Synchronization:** servizio NTP o equivalente, con protezione contro manipolazioni e attenzione all'orologio necessario per TLS.
- **Captive Portal Detection:** rilevamento di reti che richiedono autenticazione web, senza inviare automaticamente cronologia o dati personali.

## 13.4 Protocolli e funzionalità per fasi

**Fondamenta:**
- loopback;
- Ethernet;
- ARP;
- IPv4;
- ICMP/ping;
- UDP;
- TCP;
- DHCPv4;
- DNS;
- socket API;
- routing di base.

**Seconda fase:**
- IPv6;
- ICMPv6 e Neighbor Discovery;
- SLAAC;
- DHCPv6;
- RDNSS e gestione DNS IPv6;
- TLS 1.2/1.3 tramite libreria mantenuta e verificata;
- certificati CA e gestione dell'orologio;
- captive portal detection.

**Fasi successive:**
- VLAN;
- bridge;
- forwarding e NAT;
- multicast completo;
- VPN;
- proxy di sistema;
- QoS e traffic shaping;
- policy avanzate per applicazione;
- hotspot e modalità access point Wi-Fi, se driver e normative lo consentono.

Non dichiarare una funzione supportata finché non esistono implementazione, test e documentazione delle limitazioni.

## 13.5 Wi-Fi e sicurezza delle credenziali

Requisiti:
- WPA2-Personal e WPA3-Personal come obiettivi iniziali, subordinati al supporto hardware;
- WPA-Enterprise in una fase successiva;
- credenziali Wi-Fi conservate nel NOVA Vault o in un servizio credenziali di sistema con protezione equivalente;
- nessuna password Wi-Fi nei log;
- nessuna connessione automatica a reti aperte senza scelta esplicita;
- indicazione chiara delle reti pubbliche e delle reti salvate;
- gestione di roaming, riconnessione, reti nascoste e captive portal;
- permessi separati per app che vogliono conoscere SSID, BSSID o informazioni sulla posizione derivabili dalle reti vicine.

Wi-Fi non significa soltanto un driver: richiede firmware, gestione radio, autenticazione, supplicant, regolamentazione dei canali e test su hardware reale.

## 13.6 Firewall e policy per applicazione

Il firewall deve essere un servizio integrato con il Permission Engine:
- blocco predefinito o policy esplicite da definire per il traffico in ingresso;
- controllo del traffico in uscita per applicazione;
- regole per profilo di rete;
- autorizzazioni temporanee e revocabili;
- distinzione tra app native, servizi di sistema e processi Linux compatibili;
- protezione contro regole duplicate o ambigue;
- audit locale delle modifiche;
- modalità offline e funzionamento senza cloud.

Il firewall non deve dipendere dall'AI. L'AI può spiegare una connessione o suggerire una regola, ma la decisione viene applicata dal Permission Engine deterministico dopo l'autorizzazione prevista.

## 13.7 API e compatibilità

Progettare:
- API native Rust per applicazioni NOVA;
- socket API documentata;
- compatibilità progressiva con interfacce POSIX/BSD socket;
- mapping delle chiamate Linux necessarie alle applicazioni compatibili;
- supporto a `poll`/`select` e, successivamente, a un meccanismo efficiente per molti descrittori;
- gestione coerente di errori, timeout, DNS e certificati.

Non inventare una nuova API incompatibile se un'interfaccia standard e sicura soddisfa il requisito. Le API interne possono essere NOVA-specifiche, ma il livello applicativo deve favorire portabilità.

## 13.8 Strumenti di sistema

Prevedere strumenti equivalenti, con sintassi NOVA:
- `nova-net` — panoramica e gestione rete;
- `nova-ip` — interfacce, indirizzi e rotte;
- `nova-ping` — test ICMP;
- `nova-dns` — diagnostica DNS;
- `nova-netstat` o equivalente — socket e connessioni;
- `nova-wifi` — scansione e connessione Wi-Fi;
- `nova-trace` — percorso rete, se implementato;
- `nova-firewall` — stato e regole, con autorizzazione amministrativa.

La GUI deve mostrare Ethernet/Wi-Fi, stato, reti disponibili, profilo firewall, VPN future e diagnostica senza esporre credenziali.

## 13.9 Test e criteri di accettazione

Ogni livello deve essere testabile separatamente. Test obbligatori:
- loopback IPv4/IPv6;
- DHCP e configurazione statica;
- DNS, cache e timeout;
- TCP client/server e UDP;
- connessione persa e ripristinata;
- più interfacce e routing;
- MTU e pacchetti frammentati secondo il comportamento previsto;
- IPv6 SLAAC e Neighbor Discovery;
- socket blocking/non-blocking e polling;
- certificati TLS validi, scaduti, non attendibili e hostname errato;
- firewall e isolamento tra applicazioni;
- driver virtuali QEMU;
- stress, fuzzing dei parser e pacchetti malformati;
- sospensione/ripresa e hot-plug dei dispositivi supportati.

Ogni test deve registrare ambiente, dispositivo virtuale/reale, risultato e limitazioni. In QEMU iniziare da `virtio-net`; aggiungere modelli ulteriori quando il driver framework lo consente.

## 13.10 Dipendenze e librerie da valutare

- `smoltcp` come candidato Rust per stack TCP/IP embedded/event-driven;
- librerie Rust mantenute per TLS e crittografia;
- strumenti di test di rete host-side;
- backend di rete QEMU per test deterministici.

Prima dell'adozione verificare licenza, manutenzione, vulnerabilità note, protocolli mancanti, prestazioni, allocazioni, API, supporto IPv6 e possibilità di integrare il modello ibrido NOVA. Non assumere che una libreria sia completa solo perché è scritta in Rust.

## 13.11 Moduli indicativi

- `nova-net-core`
- `nova-net-device`
- `nova-net-stack`
- `nova-net-sockets`
- `nova-net-config`
- `nova-dns`
- `nova-routing`
- `nova-firewall`
- `nova-wifi`
- `nova-network-manager`
- `nova-network-diagnostics`
- `nova-time-sync`

Non creare tutti i crate all'inizio: separare i moduli quando le interfacce sono stabili e la separazione riduce davvero accoppiamento o privilegi.

## 13.12 Decisioni aperte

- stack nel kernel, user-space o ibrido;
- scelta definitiva della libreria/protocolli;
- ABI socket e compatibilità POSIX;
- modello firewall e default per le app;
- supporto Wi-Fi iniziale e chipset prioritari;
- VPN e proxy di sistema;
- policy multicast, forwarding e NAT;
- gestione DNS cifrato (DoT/DoH) e relativa privacy;
- eventuale servizio di rete per Linux Compatibility Layer.

---

# PARTE IX — PACCHETTI E COMPATIBILITÀ

# 14. NOVA Package System

**DECISO:** supportare sia pacchetti NOVA nativi sia applicazioni/pacchetti Linux attraverso la compatibilità.

Estensione `.nova` proposta ma non definitiva.

## 13.1 Pacchetto nativo NOVA

Il manifest dovrà descrivere:
- identificativo univoco;
- nome e descrizione;
- versione;
- publisher;
- firma e provenienza;
- hash/integrità;
- architetture supportate;
- dipendenze;
- entry point;
- permessi/capability;
- risorse;
- procedure di installazione, aggiornamento e rimozione.

## 13.2 Pacchetti Linux

Il supporto ai formati e agli strumenti Linux sarà progressivo. Valutare i formati esistenti, ma non eseguire script privilegiati senza controllo e senza una policy esplicita.

I pacchetti Linux non diventano automaticamente pacchetti NOVA. Devono restare distinti per dipendenze, runtime, permessi, aggiornamenti e isolamento.

## 13.3 NOVA Store

Un'unica interfaccia può presentare entrambe le famiglie, indicando chiaramente:
- origine del software;
- publisher;
- firma e provenienza;
- permessi;
- compatibilità;
- dipendenze;
- modalità di aggiornamento;
- livello di isolamento.

# 15. Linux Compatibility Layer

**DECISO:** NOVA deve avere un livello di compatibilità Linux.

## 14.1 Componenti da progettare

- ELF loader;
- ABI e system call;
- processi e thread;
- memoria virtuale e mapping;
- file descriptor;
- segnali;
- IPC e primitive attese dalle applicazioni;
- filesystem e permessi;
- librerie dinamiche;
- runtime;
- rete;
- audio;
- grafica e finestre;
- gestione pacchetti e dipendenze.

## 14.2 Strategia progressiva proposta

1. strumenti CLI e applicazioni semplici;
2. runtime e librerie comuni;
3. applicazioni grafiche;
4. audio/video e periferiche;
5. applicazioni complesse e casi particolari.

Non promettere compatibilità universale. Ogni release deve pubblicare una matrice di compatibilità realmente testata.

## 14.3 Decisioni ancora aperte

- prima ABI Linux supportata;
- architetture supportate per ogni ABI;
- versioni e syscall target;
- strategia per librerie;
- runtime grafico;
- audio;
- gestione pacchetti Linux;
- eventuale riuso di componenti esistenti e relative licenze.

---

# PARTE X — AGGIORNAMENTI

# 16. Aggiornamenti atomici

**DECISO:** aggiornamenti atomici con rollback.

**PROPOSTA:** modello A/B o deployment equivalente.

## 15.1 Flusso

1. Scaricare l'aggiornamento.
2. Verificare firma e integrità.
3. Verificare compatibilità e dipendenze.
4. Preparare lo slot/deployment inattivo.
5. Verificare metadata e componenti.
6. Impostare il nuovo deployment per l'avvio.
7. Avviare in modalità di prova.
8. Verificare i servizi essenziali.
9. Confermare il deployment oppure tornare alla versione precedente.

## 15.2 Dati utente e migrazioni

- separare dati utente e configurazioni dall'immagine di sistema;
- versionare le migrazioni;
- prevedere backup e verifica;
- rendere le migrazioni reversibili quando possibile;
- documentare i casi in cui un rollback non può annullare una modifica ai dati.

OSTree e sistemi A/B esistenti possono essere studiati come riferimenti; non sono una scelta di implementazione già approvata.

---

# PARTE XI — GRAFICA E DESKTOP

# 17. NOVA UI Toolkit

**DECISO:** toolkit nativo NOVA scritto in Rust.

Raccomandazione: costruire un toolkit originale sopra librerie mature di rendering, font e input, senza riscrivere da zero tutto lo stack grafico.

## 16.1 Moduli proposti

- `nova-ui-core`;
- `nova-renderer`;
- `nova-theme`;
- `nova-motion`;
- `nova-accessibility`;
- `nova-input`;
- `nova-window-api`.

## 16.2 Requisiti

- layout e widget;
- rendering GPU;
- font shaping e testo;
- input tastiera, mouse e touch;
- accessibilità;
- scaling HiDPI;
- localizzazione;
- animazioni;
- gestione finestre;
- temi;
- test visuali e di accessibilità.

## 16.3 Tecnologie da valutare

- wgpu;
- Vulkan e altri backend;
- librerie mature per font, input e rendering;
- Iced e Slint come riferimenti da studiare.

Iced e Slint non sono stati scelti come toolkit di NOVA. La decisione approvata è realizzare un toolkit nativo NOVA.

## 17.1 Architettura grafica e Graphics Server

**APPROVATO A LIVELLO ARCHITETTURALE:** Graphics Server in user-space, con primitive hardware protette nel kernel/driver. Il compositor e la shell sono componenti NOVA originali.

### Componenti

- **Display Manager:** monitor, modalità, risoluzione, refresh rate, hot-plug e configurazione multi-monitor.
- **Window Manager:** finestre, focus, stacking, dimensioni, workspaces e regole.
- **Compositor:** composizione delle superfici, presentazione, sincronizzazione e frame scheduling.
- **Input Manager:** tastiera, mouse, touch, gesture, penna e dispositivi assistivi.
- **Rendering Engine:** primitive 2D, texture, animazioni ed effetti.
- **Font/Text Engine:** shaping, rasterizzazione, fallback e scaling.
- **Theme/Motion Engine:** temi, transizioni e animazioni accessibili.
- **Accessibility Service:** semantica UI, screen reader, contrasto e navigazione.
- **Desktop Shell:** dock, launcher, pannelli, notifiche e centro di controllo.

### Modello delle superfici

Ogni applicazione disegna nella propria superficie. Il Compositor riceve handle/superfici tramite API autorizzate e compone l'output. Le applicazioni non possono leggere o modificare direttamente le superfici di altre applicazioni.

L'accesso a screenshot, screen recording, clipboard e condivisione di finestre deve passare dal Permission Engine con autorizzazione esplicita e indicatore visibile quando appropriato.

### Isolamento e recovery

- Graphics Server e compositor eseguiti con privilegi minimi;
- interfacce IPC versionate e con limiti;
- crash di un'app grafica isolato dal compositor;
- recovery del compositor o sessione grafica di emergenza quando tecnicamente possibile;
- fallback software se la GPU non è disponibile;
- il crash di un componente user-space non deve causare il crash del kernel.

Un crash del driver GPU o un reset hardware può rendere impossibile preservare tutte le superfici: il sistema deve tentare il recovery, informare l'utente e registrare diagnostica locale redatta.

### Rendering

`wgpu` è il candidato principale per l'astrazione di rendering. Il toolkit NOVA rimane proprietario e originale; backend Vulkan/OpenGL o altri vengono scelti in base al supporto reale. Il software renderer è necessario per test, recovery e hardware senza accelerazione.

### Requisiti desktop

- multi-monitor con scaling indipendente;
- DPI e font scaling;
- refresh rate multipli e sincronizzazione;
- aggiornamento parziale delle superfici quando utile;
- finestre ad alta frequenza senza penalizzare il resto del desktop;
- blur, trasparenze ed effetti disattivabili;
- riduzione animazioni e opzioni accessibilità;
- HDR e refresh rate variabile come obiettivi successivi, non requisiti iniziali.

### Prestazioni e misurazioni

Obiettivo di progetto: desktop fluido a 60 FPS su hardware dichiarato supportato; frequenze superiori quando monitor e GPU lo consentono. Misurare frame time, latenze input-to-photon ove possibile, uso CPU/GPU, memoria e stuttering. Non dichiarare prestazioni sulla sola base del frame rate medio.

# 18. NOVA Desktop Shell

Componenti previsti:
- NOVA Top Bar;
- NOVA Dock;
- NOVA Launcher;
- NOVA Widgets;
- NOVA Workspaces;
- centro notifiche;
- Control Center;
- gestione finestre;
- file manager.

Funzioni:
- desktop virtuali;
- finestre affiancate e layout;
- ricerca universale;
- notifiche;
- pannello rapido;
- widget;
- multi-monitor;
- scaling;
- temi;
- personalizzazione;
- accessibilità.

## 17.1 Adaptive Workspaces

Profili possibili:
- Work;
- Gaming;
- Development;
- Creative;
- Study.

Il sistema può suggerire ambienti e layout, ma l'utente deve poterli controllare e modificare.

# 19. Applicazioni native previste

- NOVA Files;
- NOVA Store;
- NOVA Settings;
- NOVA System Monitor;
- NOVA Security Center;
- NOVA Audio;
- NOVA Display;
- NOVA Power;
- NOVA Accessibility;
- NOVA Accounts;
- NOVA Terminal;
- NOVA Browser;
- NOVA Vault.

Le applicazioni devono usare le API e il toolkit NOVA ufficiali, rispettare capability e sandbox e non duplicare logiche privilegiate.

---

# PARTE XII — AI DI SISTEMA

# 20. NOVA Intelligence Service

**DECISO:** AI integrata nell'esperienza di sistema.

Moduli proposti:
- NOVA Assistant;
- NOVA Diagnostics;
- NOVA Resource Advisor;
- NOVA Security Advisor;
- NOVA Search Intelligence;
- NOVA Context Engine.

## 19.1 Casi d'uso

- spiegare errori;
- suggerire ottimizzazioni;
- aiutare nella ricerca di file e impostazioni;
- spiegare avvisi di sicurezza;
- analizzare diagnostica autorizzata;
- consigliare profili di risorse;
- assistere l'utente nelle operazioni di sistema.

## 19.2 Regole di sicurezza

Architettura:
`AI Advisor -> Deterministic Policy/Permission Engine -> Privileged Service/Kernel`

L'AI:
- non accede direttamente al kernel;
- non può concedersi privilegi;
- non esegue azioni sensibili senza autorizzazione;
- non deve accedere automaticamente a password, cookie, chiavi o dati NOVA Vault;
- non invia automaticamente dati personali a servizi cloud.

## 19.3 Privacy e consumo risorse

- elaborazione locale ove possibile;
- cloud opzionale con consenso esplicito;
- moduli disattivabili;
- modalità leggere;
- nessun modello pesante sempre attivo per obbligo;
- consumo CPU/RAM misurabile;
- possibilità di disabilitare singole funzioni.

## 19.4 Aspetti da decidere

- modelli e runtime;
- dimensioni e requisiti hardware;
- licenze;
- aggiornamento modelli;
- sandbox;
- fonti di contesto consentite;
- retention dei dati;
- policy per chiamate cloud.

---

# PARTE XIII — SICUREZZA

# 21. NOVA Security Framework

Approccio a più livelli.

## 20.1 Livelli

1. **Secure/Verified Boot:** UEFI Secure Boot, TPM dove disponibile, verifica firmware e catena di avvio.
2. **Application Shield:** sandbox, capability e least privilege.
3. **Threat Detection:** rilevamento comportamentale di file/processi e minacce note.
4. **Ransomware Defense:** monitoraggio modifiche anomale, snapshot e recupero.
5. **Security Updates:** aggiornamenti firmati, atomici e rollback.

## 20.2 Principi

- protezione stratificata;
- scansioni incrementali/on-access;
- caching di hash e verifiche;
- scansioni approfondite in base al rischio;
- quote CPU/I/O per i servizi di sicurezza;
- nessuna scansione completa ripetuta senza necessità;
- AI come supporto, mai unico decisore;
- funzionamento locale/offline quando possibile;
- telemetria OFF per default;
- firewall;
- cifratura;
- gestione permessi;
- audit;
- fuzzing;
- penetration test;
- vulnerability disclosure e possibile bug bounty.

## 20.3 Applicazioni esterne e non ufficiali

L'amministratore può installare software esterno che ritiene affidabile, ma:
- l'origine deve essere mostrata;
- la firma/hash/versione devono essere registrati quando disponibili;
- i permessi devono essere espliciti;
- il software deve restare sandboxed;
- i permessi devono essere revocabili;
- gli aggiornamenti devono essere ricontrollati.

Un override amministrativo non deve disabilitare l'integrità del kernel o annullare l'isolamento di sicurezza.

Non aiutare a bypassare licenze o a craccare software.

## 20.4 Limiti realistici

Nessun sistema operativo è invulnerabile. Rust riduce alcune classi di errori di memoria, ma non elimina bug logici, vulnerabilità nelle dipendenze, errori in codice `unsafe`, malware o difetti di configurazione.

---

# PARTE XIV — NOVA BROWSER

# 22. NOVA Browser

Nome approvato: NOVA Browser.

Obiettivi:
- browser Rust-first;
- UI premium coerente con NOVA OS;
- motore web esistente, non scritto da zero;
- valutare Servo come candidato Rust, verificandone maturità e compatibilità;
- valutare Chromium come alternativa o soluzione transitoria se necessario.

Non dichiarare Servo production-ready senza una valutazione aggiornata e test reali.

## 21.1 Funzioni

- schede;
- barra indirizzi/ricerca;
- preferiti e raccolte;
- cronologia;
- download;
- reader mode;
- navigazione privata;
- pannello laterale;
- permessi per sito;
- gestione cookie e dati sito;
- protezione anti-phishing;
- controllo download;
- anti-tracking configurabile;
- isolamento processi/schede dove supportato;
- integrazione con NOVA Vault.

## 21.2 NOVA Web Shield

- anti-phishing;
- controlli sui download;
- protezione anti-tracking;
- avvisi HTTPS/certificati;
- avvisi per login sospetti;
- permessi per camera, microfono, posizione e notifiche;
- modalità Balanced, Strict e Custom.

La protezione deve evitare falsi positivi eccessivi. Non promettere che ogni malware o truffa sarà rilevato.

## 21.3 Decisioni esplicite sulla privacy browser

- telemetria OFF per default;
- sync OFF;
- nessun account obbligatorio;
- nessuna sincronizzazione cloud;
- nessun invio automatico di URL o cronologia;
- nessun ad identifier;
- nessun reporting silenzioso;
- diagnostica/crash report solo con consenso esplicito e anteprima dei dati;
- richieste web necessarie alla navigazione consentite;
- aggiornamenti software firmati e aggiornamenti delle liste di sicurezza distinguibili dalla telemetria.

## 21.4 Funzioni ancora da decidere

- motore web definitivo;
- supporto estensioni;
- funzionalità AI browser;
- import/export;
- sincronizzazione: resta OFF e non prevista nella baseline corrente.

---

# PARTE XV — NOVA VAULT

# 23. NOVA Vault

NOVA Vault è il sistema locale per proteggere dati personali e dati browser.

Moduli concettuali:
- Password Vault;
- Cookie Store;
- History Store;
- Session Store;
- NOVA Crypto Service;
- Storage;
- Backup/Recovery.

## 22.1 Decisioni esplicite approvate

| Impostazione | Scelta |
|---|---|
| Sblocco ordinario | Password principale + biometria quando disponibile |
| Biometria | Opzionale e dipendente da OS/hardware |
| Auto-lock | 5 minuti |
| Cronologia | 30 giorni |
| Backup | Automatico |
| Destinazione backup | Supporto esterno selezionato dall'utente |
| Backup | Cifrato |
| Recupero | Chiave personale di recupero |
| Cloud | No |
| Telemetria | No |
| Sync | No |

## 22.2 Password

- cifratura;
- password principale;
- biometria come autorizzazione all'uso di una chiave protetta dal sistema, non come sostituto della crittografia;
- auto-lock;
- autofill vincolato all'origine completa (origin), non soltanto al nome visualizzato del dominio;
- avvisi password deboli/riutilizzate;
- generatore;
- esportazione protetta con ri-autenticazione.

Non memorizzare template biometrici nel browser. La biometria deve essere gestita dal servizio di autenticazione del sistema operativo.

## 22.3 Cookie

- isolamento per sito;
- gestione cookie di terze parti;
- rispetto di HttpOnly, Secure e SameSite;
- cancellazione per sito;
- token di sessione trattati come credenziali.

## 22.4 Cronologia

- conservazione 30 giorni;
- esclusione modalità privata;
- cancellazione per intervallo o sito;
- dati locali;
- nessuna trasmissione;
- rimozione, ove possibile, di parametri di tracking e valori sensibili negli URL.

## 22.5 Sessioni

- ripristino sessioni normali;
- sessioni temporanee;
- sessioni private effimere;
- i dati privati vengono eliminati alla chiusura delle finestre private;
- le finestre private non vengono ripristinate.

Eliminare una sessione locale non revoca automaticamente le sessioni già attive sui server dei siti web.

## 22.6 Crittografia e gestione chiavi

Proposte tecniche da validare:
- librerie crittografiche revisionate;
- Argon2id per derivazione di chiavi da password;
- AES-256-GCM o ChaCha20-Poly1305 per cifratura autenticata;
- nonce unici e gestione rigorosa;
- DEK separate per i diversi store;
- KEK per proteggere le DEK;
- protezione delle chiavi tramite key store del sistema e TPM quando disponibile;
- minimizzazione del plaintext in memoria e nei log.

Non inventare algoritmi o protocolli crittografici. La progettazione finale deve essere revisionata e testata.

## 22.7 Storage e database

SQLite può essere valutato per dati strutturati, con transazioni e migrazioni. Non è necessario forzare tutti gli store in un unico database.

Proteggere:
- journal;
- file temporanei;
- cache;
- backup;
- copie e versioni precedenti.

La sovrascrittura sicura su SSD non è garantita. Valutare cancellazione crittografica e gestione di tutte le copie.

## 22.8 Backup e recupero

- backup automatico;
- locale e cifrato;
- supporto esterno scelto dall'utente;
- nessun cloud;
- chiave personale di recupero;
- chiave mostrata una sola volta e custodita dall'utente;
- non memorizzare la chiave di recupero in chiaro accanto al backup;
- integrità e autenticità verificate al ripristino;
- restore senza sovrascrivere dati esistenti senza conferma;
- possibilità di cambiare/ruotare le chiavi.

Perdita della chiave di recupero può comportare perdita permanente dei dati del backup. Deve essere comunicato chiaramente.

Il backup automatico deve segnalare quando il supporto esterno non è disponibile. È possibile valutare una staging area locale cifrata, ma non deve essere confusa con un backup esterno aggiornato.

## 22.9 Contenuti backup v1

| Dato | Backup v1 |
|---|---|
| Password | Sì |
| Preferiti | Sì |
| Impostazioni | Sì |
| Cronologia | Solo fino a 30 giorni |
| Cookie | No, inizialmente |
| Sessioni attive | No, inizialmente |
| Cache e temporanei | No |

Rotazione proposta da valutare: 7 giornalieri, 4 settimanali, 3 mensili. Non è ancora una decisione approvata. La retention deve valere anche per le versioni di backup.

---

# PARTE XVI — STRUTTURA DEL PROGETTO

# 24. Repository Rust proposto

La struttura seguente è indicativa e può evolvere, purché restino chiari i confini architetturali.

```text
nova-os/
├── README.md
├── LICENSE
├── CONTRIBUTING.md
├── SECURITY.md
├── Cargo.toml
├── rust-toolchain.toml
├── .cargo/
├── docs/
│   ├── architecture/
│   ├── decisions/
│   ├── boot/
│   ├── kernel/
│   ├── drivers/
│   ├── storage/
│   ├── security/
│   ├── compatibility/
│   ├── desktop/
│   └── roadmap/
├── boot/
│   ├── nova-boot-protocol/
│   ├── nova-bootloader-integration/
│   └── nova-boot-manager/       # fase successiva
├── kernel/
│   ├── nova-kernel/
│   ├── nova-scheduler/
│   ├── nova-memory/
│   ├── nova-process/
│   ├── nova-capability/
│   ├── nova-sandbox/
│   ├── nova-ipc/
│   ├── nova-interrupts/
│   ├── nova-security-core/
│   └── nova-hal/
│       ├── x86_64/
│       └── aarch64/
├── drivers/
│   ├── nova-driver-core/
│   ├── nova-driver-user/
│   ├── nova-driver-kernel/
│   ├── nova-device-manager/
│   ├── nova-driver-manifest/
│   └── devices/
├── storage/
│   ├── nova-storage/
│   ├── nova-vfs/
│   ├── nova-filesystem/
│   ├── nova-crypto/
│   └── nova-snapshot/
├── services/
│   ├── nova-resource-manager/
│   ├── nova-permission-engine/
│   ├── nova-service-manager/
│   ├── nova-network-manager/
│   ├── nova-network-stack/
│   ├── nova-network-policy/
│   ├── nova-dns/
│   ├── nova-wifi/
│   ├── nova-bluetooth/
│   ├── nova-audio/
│   ├── nova-power/
│   ├── nova-time/
│   ├── nova-input/
│   ├── nova-security/
│   ├── nova-update/
│   └── nova-package-manager/
├── compatibility/
│   ├── nova-linux-abi/
│   ├── nova-linux-runtime/
│   └── nova-linux-packages/
├── graphics/
│   ├── nova-ui-core/
│   ├── nova-renderer/
│   ├── nova-graphics-server/
│   ├── nova-display-manager/
│   ├── nova-compositor/
│   ├── nova-window-manager/
│   ├── nova-gpu-manager/
│   ├── nova-gpu-api/
│   ├── nova-input/
│   ├── nova-font/
│   ├── nova-theme/
│   └── nova-accessibility/
├── intelligence/
│   ├── nova-ai-service/
│   ├── nova-context/
│   ├── nova-diagnostics/
│   └── nova-resource-advisor/
├── desktop/
│   ├── nova-shell/
│   ├── nova-files/
│   ├── nova-settings/
│   ├── nova-store/
│   ├── nova-browser/
│   └── nova-vault/
├── sdk/
│   ├── nova-sdk/
│   └── nova-ui/
├── tools/
│   ├── image-builder/
│   ├── test-runner/
│   └── development/
└── tests/
    ├── kernel/
    ├── boot/
    ├── drivers/
    ├── storage/
    ├── security/
    ├── updates/
    ├── graphics/
    └── compatibility/
```

Non creare necessariamente tutti questi crate al primo giorno. Aggiungerli quando esiste un obiettivo concreto e un confine architetturale definito.

---

# PARTE XVII — AMBIENTE DI SVILUPPO

# 25. Strategia approvata: Rust + QEMU, x86-64 prima

**DECISO:** iniziare in ambiente virtualizzato, prima x86-64; poi hardware reale e ARM64.

## 24.1 Principi

- non installare il sistema in sviluppo sul computer principale;
- usare immagini disco di test;
- usare snapshot VM;
- automatizzare build e test;
- registrare le versioni degli strumenti;
- riprodurre i test;
- passare all'hardware reale solo quando esistono motivazioni e procedure sicure.

## 24.2 Toolchain da valutare e configurare

- Rust stable e/o toolchain specifica per kernel, secondo le esigenze;
- Cargo;
- target `no_std`;
- QEMU;
- firmware UEFI virtuale, per esempio OVMF se compatibile con il flusso scelto;
- GDB;
- Git;
- CI;
- strumenti per generare immagini avviabili.

Le versioni effettive devono essere selezionate e bloccate nel repository. Non assumere che ogni comando o pacchetto sia già installato.

## 24.3 Build riproducibile

Creare:
- `rust-toolchain.toml`;
- configurazione Cargo;
- script documentati per build;
- script per generare immagini;
- script per avviare QEMU;
- test automatici;
- CI che verifichi almeno formattazione, lint e build dei target supportati.

---

# PARTE XVIII — ANALISI COMPARATIVA E REVISIONE ARCHITETTURALE

# 26. Cosa imparare dai sistemi Rust esistenti

Questa sezione registra gli spunti di progettazione emersi dall'analisi di RustOS, Redox OS e Tifflin. Non costituisce un'approvazione a copiare il loro codice o la loro architettura. Prima di riutilizzare codice, verificare licenza, provenienza, dipendenze, manutenzione e compatibilità con NOVA.

## 26.1 RustOS-Dev/RustOS — riferimento per funzionalità concrete

Aspetti da studiare:
- boot UEFI e passaggio esplicito dei dati di boot;
- SMP, interrupt controller, PCIe e DMA;
- processi ring 3, address space distinti, ELF, `fork`/`exec`, `mmap`, thread e futex;
- VFS e separazione tra block layer e filesystem;
- stack TCP/IP, socket, DHCP, DNS, IPv4/IPv6;
- driver virtio-net, Ethernet, USB Ethernet e Wi-Fi;
- strumenti di rete e scenari di test automatici;
- documentazione separata per architettura, networking, Wi-Fi, audio, hardware e limitazioni.

**Da portare in NOVA:**
1. un piano networking esplicito e verificabile, come nel capitolo 13;
2. un'interfaccia comune `NetDevice` o equivalente;
3. test host-side per librerie pure e test QEMU end-to-end;
4. una tabella pubblica delle funzionalità: implementato, parziale, non implementato, non verificato su hardware;
5. una matrice hardware/driver con versioni firmware e risultati di test;
6. compatibilità Linux trattata come ABI completa e progressiva, non come semplice caricamento ELF.

**Da non copiare automaticamente:**
- il kernel monolitico, perché NOVA ha approvato un kernel ibrido;
- l'idea che uno stack in-kernel sia necessariamente la scelta definitiva;
- l'elenco di dispositivi supportati senza ripetere test indipendenti.

La documentazione RustOS mostra anche che un sistema può avere molte funzioni implementate ma limitazioni importanti, ad esempio su firewall, NAT, multicast, IPv6 avanzato, Wi-Fi enterprise e TLS. NOVA deve rendere visibili questi limiti.

## 26.2 Redox OS — riferimento per isolamento, IPC e servizi

Aspetti da studiare:
- servizi e driver in user-space;
- IPC attraverso interfacce coerenti;
- namespace che limitano quali risorse un processo può vedere;
- schemi/servizi che espongono risorse attraverso interfacce uniformi;
- separazione dei privilegi e possibilità di riavvio dei servizi;
- obiettivo multiarchitettura e attenzione a correttezza, sicurezza e pragmatismo.

**Da portare in NOVA:**
1. un modello di capability e namespace coerente per processi, app, driver e servizi;
2. interfacce IPC versionate, con timeout, backpressure, limiti di messaggi e gestione crash;
3. servizi user-space riavviabili con supervisore;
4. apertura esplicita delle risorse necessarie all'avvio e riduzione dei privilegi successiva;
5. possibilità di nascondere a un'app interfacce di rete, dispositivi o servizi non autorizzati.

**Da non copiare automaticamente:**
- l'architettura microkernel completa, che non è la scelta approvata per NOVA;
- l'uso di IPC per ogni operazione senza misurare latenza, throughput e complessità;
- un modello di permessi che confonda identità utente, namespace e capability: NOVA deve definire chiaramente ciascun livello.

## 26.3 Tifflin — riferimento sperimentale

Spunti:
- separazione delle responsabilità tra kernel e userland;
- API a oggetti e moduli caricabili con dipendenze;
- attenzione all'indipendenza dall'architettura.

Lezioni:
- mantenere interfacce piccole e testabili;
- non dichiarare supporto ARM64 finché boot, interrupt, MMU, timer, driver e test non sono passati su piattaforme reali o virtuali pertinenti;
- tenere il progetto sperimentale come fonte di idee, non come baseline di produzione.

## 26.4 Librerie esterne

`smoltcp` è un candidato per il networking, non una scelta definitiva. La valutazione deve includere protocolli mancanti, supporto IPv6, API, prestazioni, manutenzione, licenza, sicurezza e adattamento alle esigenze desktop.

Valutare anche librerie esistenti per:
- TLS e certificati;
- parsing URL/HTTP;
- USB e descrittori;
- firmware e tabelle ACPI;
- rendering, font e input;
- filesystem e crittografia.

Preferire librerie mantenute, con licenze compatibili, test e audit ragionevoli. Evitare dipendenze duplicate e versioni non bloccate.

# 27. Aree di sistema da non lasciare implicite

Le seguenti aree erano menzionate in modo incompleto o soltanto indirettamente. Devono diventare sottosistemi con responsabili, API, minacce, test e criteri di completamento.

## 27.1 Audio

- Audio Service con mixer di sistema;
- API per applicazioni;
- backend per hardware e dispositivi USB/Bluetooth;
- routing tra dispositivi;
- volume per app, mute, hot-plug;
- latenza e priorità per audio in tempo reale;
- permessi per microfono e registrazione;
- indicatori visibili quando un'app usa il microfono;
- test di glitch, underrun, sospensione/ripresa e cambio dispositivo.

Non promettere supporto universale: codec, DSP, firmware e driver variano molto.

## 27.2 Input e dispositivi

- input manager unificato per tastiera, mouse, touch, touchpad, penna, gamepad;
- hot-plug e identificazione dispositivi;
- layout tastiera, tasti speciali e rimappatura;
- accessibilità e dispositivi assistivi;
- API eventi con permessi per app;
- isolamento dell'iniezione input e protezione contro keylogging.

## 27.3 Alimentazione e gestione termica

- Power Manager;
- stati di sospensione, ripresa, ibernazione se supportata;
- batteria, alimentatore, sensori termici e ventilazione;
- profili energetici coordinati con scheduler e Resource Manager;
- gestione wake source e periferiche;
- test di resume, perdita di alimentazione e comportamento termico.

## 27.4 Tempo e orologio

- monotonic clock distinta dall'ora civile;
- RTC e sincronizzazione rete;
- fusi orari, ora legale e localizzazione;
- gestione clock non attendibile durante boot e validazione certificati;
- timer ad alta risoluzione e sleep affidabile.

## 27.5 Hardware discovery e firmware

- PCI/PCIe, ACPI su x86-64 e Device Tree dove pertinente su ARM64;
- USB, I2C, SPI, GPIO e bus comuni;
- firmware device con provenienza e versione;
- gestione errori firmware e fallback;
- tabella hardware supportato;
- nessun caricamento firmware non verificato senza policy esplicita.

## 27.6 Supervisore servizi e recovery

- Service Manager per avvio, dipendenze, restart e shutdown;
- health check e watchdog per servizi;
- limiti di restart per evitare loop;
- log strutturati con rotazione e redazione dati sensibili;
- modalità recovery e avvio minimo;
- diagnostica esportabile solo con consenso esplicito;
- protezione da crash loop e aggiornamenti falliti.

## 27.7 Identità, utenti e sessioni

- utenti e gruppi;
- autenticazione locale;
- session manager e login;
- blocco schermo e cambio utente;
- credenziali e token gestiti dal Vault/credential service;
- separazione tra privilegi amministrativi e sessione desktop;
- recupero account senza backdoor.

## 27.8 Stampa, fotocamere e periferiche multimediali

- framework stampa e coda lavori;
- fotocamera e acquisizione video;
- permessi per camera e microfono;
- indicatori hardware/software di utilizzo;
- USB, UVC e dispositivi di acquisizione;
- sandbox dei parser di documenti e media.

## 27.9 Accessibilità e localizzazione

- screen reader e API semantiche;
- navigazione completa da tastiera;
- contrasto, scaling, font e riduzione animazioni;
- sottotitoli e impostazioni audio;
- formati locali, fusi orari e tastiere;
- traduzione delle UI senza codificare stringhe nel codice.

## 27.10 Osservabilità e diagnostica

- log kernel e user-space con livelli;
- tracing e metriche;
- crash dump controllati e redatti;
- profiler CPU, memoria, I/O e rete;
- strumenti di diagnosi senza privilegi e strumenti amministrativi separati;
- nessun invio automatico di telemetria;
- retention e cancellazione dei log documentate.

## 27.11 Virtualizzazione e sviluppo

- virtio per dispositivi virtuali;
- supporto QEMU come piattaforma di test;
- snapshot e immagini di test riproducibili;
- test di fault injection;
- test multi-CPU;
- fuzzing di parser, syscall, IPC, filesystem, rete e driver;
- CI per x86-64 e, quando disponibile, ARM64.

# 28. Requisiti trasversali di qualità

Ogni sottosistema NOVA deve avere:
1. scopo e confini;
2. API/ABI documentata e versionata;
3. modello di privilegi e capability;
4. gestione errori e timeout;
5. strategia di recovery;
6. test unitari e test d'integrazione;
7. test di sicurezza e fuzzing quando appropriato;
8. metriche di prestazione;
9. matrice hardware e stato di compatibilità;
10. documentazione delle limitazioni.

Ogni funzione deve avere uno stato esplicito:
- **Progettata:** descritta, ma non implementata;
- **Implementata:** codice presente;
- **Testata in QEMU:** test virtuale superato;
- **Testata su hardware:** test fisico superato, con dispositivo e versione indicati;
- **Stabile:** criteri di qualità e regressione soddisfatti.

Non usare la parola “supportato” senza precisare il livello di verifica.

---

# PARTE XIX — ROADMAP OPERATIVA

# 29. Milestone di sviluppo

Le milestone seguenti sono una roadmap proposta. Non sono attività già completate.

## Milestone 0 — Fondazioni del repository

**Obiettivo:** repository pulito, toolchain verificata e build riproducibile.

Attività:
1. Creare repository Git `nova-os`.
2. Creare README con obiettivi e stato reale.
3. Creare `Cargo.toml` workspace iniziale.
4. Configurare `rust-toolchain.toml`.
5. Configurare formattazione e lint.
6. Aggiungere documentazione architetturale.
7. Aggiungere decision log.
8. Configurare CI.
9. Documentare dipendenze e licenze.
10. Definire convenzioni di commit e review.

Criteri di completamento:
- repository compilabile per i crate iniziali;
- CI funzionante;
- comandi documentati;
- nessun componente dichiarato implementato senza esserlo.

## Milestone 1 — Primo boot x86-64

**Obiettivo:** avviare un kernel Rust minimo in QEMU tramite UEFI.

Attività:
1. Selezionare loader/bootloader esistente.
2. Verificare licenza, manutenzione e compatibilità.
3. Definire protocollo di boot NOVA iniziale.
4. Creare crate kernel `no_std`.
5. Configurare target x86-64.
6. Implementare entry point.
7. Implementare panic handler e output diagnostico.
8. Creare immagine avviabile.
9. Avviare in QEMU con firmware UEFI.
10. Documentare log e debugging.

Criteri:
- QEMU avvia l'immagine;
- il kernel raggiunge l'entry point;
- messaggio di avvio verificabile;
- panic e errori diagnostici funzionano;
- procedura riproducibile.

Non implementare ancora scheduler completo, driver reali o filesystem.

## Milestone 2 — HAL e fondamenta CPU

Attività:
1. Definire interfacce HAL.
2. Separare codice comune da x86-64.
3. Inizializzare descrittori e interrupt secondo l'architettura.
4. Configurare timer.
5. Implementare panic/debug robusto.
6. Aggiungere test e documentazione.
7. Disegnare il percorso ARM64, senza dichiararlo supportato finché non è testato.

Criteri:
- interrupt gestiti in modo controllato;
- timer funzionante in ambiente di test;
- errori diagnostici leggibili;
- codice architetturale isolato.

## Milestone 3 — Memory Manager

Attività:
1. Definire mappa memoria e allocator fisico.
2. Progettare paging e address space.
3. Implementare allocator kernel.
4. Definire mapping e protezioni.
5. Testare allocazione/rilascio e casi limite.
6. Documentare invarianti e limiti.

Criteri:
- test automatici;
- nessuna corruzione nei test stress previsti;
- gestione errori documentata.

## Milestone 4 — Processi, thread e scheduler

Attività:
1. Finalizzare NOVA Process Model.
2. Definire thread e context.
3. Definire syscall iniziali.
4. Implementare context switching.
5. Implementare scheduler iniziale.
6. Aggiungere fairness e priorità controllate.
7. Testare starvation e carichi concorrenti.
8. Documentare classi di servizio e policy.

Criteri:
- thread multipli eseguibili;
- scheduling riproducibile nei test;
- nessuna priorità utente che possa compromettere la sicurezza del sistema.

## Milestone 5 — IPC e servizi isolati

Attività:
1. Definire IPC.
2. Implementare primitive minime.
3. Definire handle e capability.
4. Creare un primo servizio user-space.
5. Testare timeout e crash del servizio.
6. Dimostrare isolamento e recupero.

Criteri:
- comunicazione controllata;
- servizio riavviabile quando previsto;
- permessi verificati.

## Milestone 6 — Driver e dispositivi virtuali

Attività:
1. Definire Driver Framework.
2. Supportare console e dispositivi virtuali.
3. Implementare enumerazione PCI di base.
4. Aggiungere storage virtuale.
5. Aggiungere input virtuale.
6. Definire percorso per driver user-space.
7. Implementare Device Manager e manifest driver iniziali.
8. Testare timeout, crash e recovery dei driver user-space.
9. Definire primitive DMA e IOMMU con fallback documentato.

Criteri:
- dispositivi virtuali riconosciuti;
- accesso controllato;
- errori gestiti senza corrompere il kernel.

## Milestone 7 — Storage e filesystem

Attività:
1. Definire block layer.
2. Definire VFS e NOVA Storage API.
3. Confrontare filesystem candidati.
4. Verificare licenze e integrazione.
5. Selezionare filesystem per la prima versione.
6. Implementare mount e operazioni base.
7. Testare crash e recupero.
8. Documentare limiti.

Criteri:
- operazioni file di base;
- test di integrità;
- recupero verificato in scenari di test;
- scelta del filesystem motivata.

## Milestone 8 — Servizi fondamentali e sicurezza

Attività:
1. Definire identità utente e gruppi.
2. Implementare permessi e capability.
3. Definire logging/audit.
4. Implementare rete iniziale.
5. Implementare firewall e policy di base.
6. Definire sandbox.
7. Aggiungere test di sicurezza.

Criteri:
- modello di privilegi documentato;
- servizi non privilegiati per default;
- test negativi di accesso non autorizzato.

## Milestone 9 — Aggiornamenti e pacchetti

Attività:
1. Definire manifest e firma pacchetti.
2. Implementare package manager minimo.
3. Definire deployment atomico.
4. Implementare verifica integrità.
5. Implementare boot di prova e rollback.
6. Testare interruzioni durante aggiornamento.

Criteri:
- aggiornamento valido;
- aggiornamento corrotto rifiutato;
- rollback dimostrato;
- dati utente preservati nei test previsti.

## Milestone 10 — Graphics stack e desktop

Attività:
1. Definire display abstraction e input protocol.
2. Implementare output grafico iniziale e software renderer.
3. Avviare il Graphics Server in user-space.
4. Integrare virtio-gpu in QEMU e il GPU Manager iniziale.
5. Progettare superfici, compositor e window manager.
6. Implementare il toolkit NOVA UI sopra backend verificati.
7. Implementare NOVA Shell.
8. Aggiungere accessibilità, scaling e multi-monitor.
9. Testare fallback software, crash app e recovery grafico.
10. Creare prime applicazioni di sistema.

Criteri:
- desktop avviabile in QEMU con software renderer e/o virtio-gpu;
- finestre e input funzionanti;
- processi grafici isolati e superfici non accessibili senza permesso;
- test di scaling e accessibilità di base;
- frame time, uso CPU/GPU e fallback misurati;
- limiti hardware documentati.

## Milestone 10B — Accelerazione GPU su hardware reale

**Obiettivo:** aggiungere accelerazione GPU fisica senza bloccare la stabilità del desktop.

Attività:
1. Selezionare un singolo dispositivo GPU di riferimento dopo audit di driver, firmware e licenze.
2. Verificare il percorso kernel/user-space e l'eventuale riuso di componenti esistenti.
3. Implementare integrazione GPU Manager, memoria e sincronizzazione.
4. Testare isolamento tra processi, timeout, reset e memoria esaurita.
5. Verificare multi-monitor e carichi misti desktop/video/3D.
6. Pubblicare Tier di compatibilità e limitazioni.
7. Solo dopo stabilizzazione, valutare una seconda famiglia GPU.

Criteri:
- hardware e revisione esattamente identificati;
- suite grafica e test di stabilità superati;
- recovery documentato;
- fallback software funzionante;
- nessuna promessa generalizzata oltre i dispositivi testati.

## Milestone 11 — Linux Compatibility Layer

Attività:
1. Scegliere ABI iniziale.
2. Definire ELF loader.
3. Implementare syscall e runtime minimi.
4. Eseguire programmi CLI di test.
5. Aggiungere librerie e dipendenze.
6. Progredire verso GUI e audio.
7. Pubblicare matrice di compatibilità.

Criteri:
- suite di test riproducibile;
- compatibilità dichiarata solo per applicazioni testate.

## Milestone 12 — NOVA Browser e NOVA Vault

Attività:
1. Valutare motore browser.
2. Definire integrazione con NOVA UI.
3. Implementare privacy e permessi.
4. Implementare NOVA Vault e key management.
5. Implementare backup cifrato esterno.
6. Testare recovery e perdita supporto.
7. Verificare assenza di telemetria non autorizzata.

Criteri:
- test di privacy;
- test di cifratura e restore;
- permessi browser verificati;
- nessun accesso AI non autorizzato ai segreti.

## Milestone 13 — ARM64

Attività:
1. Selezionare piattaforma ARM64 di riferimento.
2. Completare HAL ARM64.
3. Definire boot specifico.
4. Testare memoria, interrupt e timer.
5. Portare driver essenziali.
6. Eseguire test di compatibilità.

Criteri:
- boot verificato su target ARM64 dichiarato;
- test essenziali superati;
- matrice hardware pubblicata.

## Milestone 14 — Stabilizzazione e release

Attività:
1. Test di regressione completi.
2. Fuzzing delle interfacce esposte.
3. Audit dipendenze.
4. Test crash e power loss.
5. Test aggiornamento/rollback.
6. Benchmark.
7. Test su hardware supportato.
8. Documentazione utente e sviluppatore.
9. Processo vulnerability disclosure.
10. Preparazione release e recovery media.

Criteri:
- release riproducibile;
- limiti documentati;
- test critici superati;
- nessuna funzione dichiarata stabile senza evidenza.

---

# PARTE XX — TEST, QUALITÀ E SICUREZZA DELLO SVILUPPO

# 30. Strategia di test

Ogni sottosistema deve avere una strategia adatta al proprio rischio.

## 26.1 Tipi di test

- unit test;
- integration test;
- test di boot;
- test in QEMU;
- test su hardware reale;
- test di regressione;
- stress test;
- fuzzing;
- test di sicurezza;
- benchmark;
- test di recupero e rollback.

## 26.2 Test specifici kernel

- allocator;
- page tables;
- interrupt;
- timer;
- context switching;
- scheduler;
- IPC;
- syscall;
- protezione memoria;
- gestione panic.

## 26.3 Test storage

- scrittura/lettura;
- checksum;
- crash injection;
- recupero;
- snapshot;
- aggiornamento interrotto;
- integrità backup;
- restore.

## 26.4 Test sicurezza

- accessi non autorizzati;
- escalation privilegi;
- capability;
- sandbox escape;
- driver malformati;
- input non valido;
- dipendenze vulnerabili;
- gestione chiavi;
- privacy e telemetria.

## 26.5 Regola di release

Una release non è pronta solo perché compila. Deve superare test definiti, avere limiti dichiarati e disporre di un percorso di recovery.

---

# PARTE XXI — QUESTIONI ANCORA APERTE

# 31. Decisioni tecniche da affrontare

Queste questioni non bloccano la creazione del repository o il primo boot, ma devono essere risolte prima delle milestone che ne dipendono.

## 27.1 Kernel
- modello dettagliato di processo e thread;
- syscall ABI;
- IPC;
- modello memoria;
- collocazione esatta dei servizi;
- strategia real-time;
- gestione SMP.

## 27.2 Boot
- bootloader/loader concreto;
- protocollo di boot definitivo;
- firma e gestione chiavi;
- recovery;
- NOVA Boot Manager.

## 27.3 Driver
- API/ABI;
- modello di caricamento;
- firma;
- primo hardware reale;
- driver GPU e rete;
- firmware e licenze.

## 27.4 Filesystem
- selezione definitiva;
- VFS;
- cifratura volumi;
- snapshot;
- integrazione A/B;
- strumenti di riparazione.

## 27.5 Compatibilità Linux
- ABI iniziale;
- syscall target;
- librerie;
- package format;
- grafica;
- audio;
- matrice applicazioni.

## 27.6 Grafica
- backend;
- compositor;
- protocollo finestre;
- renderer;
- font stack;
- input;
- toolkit e API.

## 27.7 AI
- modelli;
- runtime;
- requisiti hardware;
- policy di contesto;
- integrazione cloud opzionale;
- sandbox e permessi.

## 27.8 Distribuzione
- release model;
- repository ufficiali;
- firma pacchetti;
- chiavi release;
- canale stable/beta/development;
- aggiornamenti e supporto.

---

# PARTE XXII — PRIMO INCARICO DA DARE A CLAUDE CODE

# 32. Prompt iniziale consigliato

Copiare il seguente testo in Claude Code insieme a questo documento:

```text
Stiamo avviando NOVA OS. Leggi integralmente il file
NOVA_OS_MASTER_SPECIFICATION.md prima di agire.

Questo documento è la baseline progettuale. Le decisioni marcate
DECISO sono approvate. Le voci PROPOSTA e DA DECIDERE non devono
essere trattate come decisioni definitive.

Per ora NON implementare l'intero sistema operativo.

Il primo incarico è esclusivamente la Milestone 0: fondazioni del
repository e ambiente di sviluppo.

Prima di modificare file:
1. Esamina l'ambiente e il repository esistenti.
2. Riassumi le decisioni rilevanti.
3. Proponi la struttura minima iniziale.
4. Elenca toolchain e strumenti necessari.
5. Evidenzia eventuali incompatibilità o scelte da confermare.

Poi, dopo approvazione, prepara:
- workspace Cargo minimo;
- rust-toolchain.toml;
- configurazione rustfmt e clippy;
- cartelle docs iniziali;
- README.md;
- decision log;
- CI per controlli iniziali;
- documentazione dei comandi di build e test.

Non creare ancora tutti i crate previsti nella struttura finale:
aggiungili solo quando servono a una milestone concreta.

Non implementare ancora driver reali, scheduler, filesystem,
Linux compatibility, desktop, browser o AI.

Non dichiarare completata una funzionalità che è soltanto uno stub.
Non eseguire operazioni distruttive sulla macchina host.
Non installare NOVA OS sul computer principale.

Al termine mostra:
- struttura creata;
- file modificati;
- comandi eseguiti;
- test eseguiti e risultati;
- problemi aperti;
- prossimo passo suggerito.

Attendi conferma prima di iniziare la Milestone 1.
```

---

# PARTE XXIII — STATO ATTUALE DEL PROGETTO

# 33. Stato sintetico

| Area | Stato |
|---|---|
| Visione NOVA OS | Definita |
| Scelte architetturali generali | Approvate |
| x86-64 e ARM64 | Approvati |
| Kernel ibrido | Approvato ad alto livello |
| Scheduler ibrido | Approvato ad alto livello |
| Driver misti | Approvati ad alto livello |
| Boot UEFI iniziale | Approvato |
| NOVA Boot Manager futuro | Approvato come direzione |
| QEMU-first | Approvato |
| Filesystem proprietario | Non previsto per la prima versione |
| NOVA Storage astratto | Approvato come direzione |
| Filesystem concreto | Da selezionare |
| Linux Compatibility Layer | Approvato come obiettivo |
| Pacchetti nativi e Linux | Approvati come obiettivo |
| Aggiornamenti atomici | Approvati |
| Toolkit UI Rust nativo | Approvato |
| AI integrata | Approvata con limiti |
| NOVA Security Framework | Progettato a livello generale |
| NOVA Browser | Progettato a livello generale |
| NOVA Vault | Progettato con impostazioni v1 |
| Repository | Non ancora creato/verificato |
| Codice | Non ancora iniziato |
| Test | Non ancora iniziati |
| Boot in QEMU | Non ancora verificato |
| Hardware reale | Non ancora verificato |

# 34. Prossimo passo

Il prossimo passo corretto è la **Milestone 0: creare e verificare le fondamenta del repository e della toolchain**.

Dopo la Milestone 0, passare al primo boot x86-64 in QEMU. Non iniziare contemporaneamente tutte le aree del sistema: kernel, driver, storage e desktop devono crescere in modo coordinato, ma con dipendenze e criteri di completamento chiari.

---

## Nota conclusiva

Questa specifica è la baseline iniziale di NOVA OS, non una garanzia che ogni funzione sia già realizzabile senza ulteriori scelte, ricerca o test. Claude Code deve usarla per guidare uno sviluppo incrementale, segnalando i problemi e chiedendo conferma quando una decisione importante non è stata ancora presa.

**Principio guida:** costruire NOVA OS un componente alla volta, verificando ogni fondamento prima di costruire quello successivo.


---

# REGISTRO REVISIONI DELLA SPECIFICA

## REV3 — GPU, grafica, driver, processi e permessi

**Stato:** aggiornamento documentale completato; nessun codice del sistema operativo è stato implementato da questa revisione.

Decisioni approvate integrate:
- GPU: architettura e gestione NOVA originali con riuso selettivo di driver e backend maturi.
- Rendering: `wgpu` candidato principale, da validare; software renderer previsto per bootstrap e recovery.
- Graphics Server e Compositor in user-space.
- Toolkit NOVA e Desktop Shell originali.
- Driver Framework e Device Manager con modello misto kernel/user-space.
- IOMMU e protezione DMA quando disponibili, con fallback esplicito.
- Processi con address space isolati, capability, sandbox e limiti di risorse.
- Permessi granulari, motivati e revocabili per risorse sensibili.

Decisioni ancora da validare:
- GPU e chipset iniziale;
- driver e firmware riutilizzabili;
- backend e versione delle librerie;
- ABI del Graphics Server e delle superfici;
- dettagli di capability, handle e syscall;
- prestazioni su hardware reale.

# APPENDICE — FONTI TECNICHE COMPARATIVE

Fonti consultate per la revisione architetturale (consultazione: dicembre 2026; repository e documentazione possono cambiare):

- RustOS-Dev/RustOS — repository e panoramica: https://github.com/RustOS-Dev/RustOS
- RustOS architecture: https://github.com/RustOS-Dev/RustOS/blob/main/docs/ARCHITECTURE.md
- RustOS networking: https://github.com/RustOS-Dev/RustOS/blob/main/docs/NETWORKING.md
- RustOS limitations: https://github.com/RustOS-Dev/RustOS/blob/main/docs/LIMITATIONS.md
- RustOS Linux syscall ABI: https://github.com/RustOS-Dev/RustOS/blob/main/docs/SYSCALLS.md
- Redox OS repository: https://github.com/redox-os/redox
- Redox goals and architecture: https://github.com/redox-os/book/blob/master/src/our-goals.md
- Redox user-space services: https://github.com/redox-os/book/blob/master/src/user-space.md
- Redox schemes and namespaces: https://github.com/redox-os/website/blob/master/content/news/nlnet-cap-nsmgr-cwd.md
- Redox driver collection: https://github.com/redox-os/drivers
- Tifflin experimental OS: https://github.com/thepowersgang/rust_os
- smoltcp: https://github.com/smoltcp-rs/smoltcp

Queste fonti sono riferimenti di studio, non certificazioni indipendenti della qualità o della completezza dei sistemi descritti. Prima di adottare codice o dipendenze, verificare nuovamente lo stato del repository, la licenza, le release, le vulnerabilità e la compatibilità tecnica.


---

# REV4 — APPLICATION LIFECYCLE, SERVICE MANAGEMENT, IDENTITY, INSTALLATION AND PERFORMANCE

**Data revisione:** 25 dicembre 2026  
**Base documentale:** REV3  
**Stato:** decisioni architetturali approvate dall'utente; specifiche di dettaglio e implementazione ancora da realizzare e validare.

## 35. Regola di conservazione delle revisioni

Questa revisione è stata creata aggiungendo contenuti alla REV3. Le revisioni precedenti non devono essere sovrascritte né cancellate.

Regola permanente del progetto:
- ogni revisione deve essere un nuovo file/versione;
- la nuova revisione deve conservare integralmente il contenuto della revisione precedente;
- le nuove decisioni vanno aggiunte in sezioni dedicate;
- eventuali correzioni devono essere annotate nel registro revisioni, senza cancellare la formulazione storica;
- se una decisione precedente viene sostituita, indicare chiaramente quale decisione è superata, da quale revisione e perché;
- mantenere un registro cronologico delle modifiche.

La REV4 contiene quindi tutta la REV3, seguita dalle integrazioni qui sotto.

## 36. Application Manager — avvio e ciclo di vita delle applicazioni

**Decisione approvata: modello ibrido con Application Manager in user-space e creazione dei processi affidata al kernel.**

### 36.1 Responsabilità

Introdurre `nova-app-manager` come servizio responsabile del ciclo di vita delle applicazioni:
- ricezione delle richieste di avvio da Desktop Shell, launcher, file manager, terminale e associazioni file;
- verifica dell'identità, integrità e provenienza del pacchetto;
- lettura e validazione del manifest;
- risoluzione dei runtime e delle dipendenze dichiarate;
- richiesta al Permission Engine del profilo di sicurezza applicabile;
- richiesta al Process Manager del kernel di creare il processo;
- applicazione del profilo sandbox e delle capability prima di esporre risorse all'applicazione;
- avvio, arresto, chiusura e riavvio controllato;
- gestione delle associazioni tra tipi di file, URI e applicazioni;
- comunicazione dello stato al Desktop Shell;
- gestione degli aggiornamenti applicativi separatamente dagli aggiornamenti del sistema.

L'Application Manager non deve diventare un kernel privilegiato parallelo. Le verifiche e le operazioni privilegiate restano nei componenti che possiedono l'autorità appropriata: kernel, Permission Engine, Package Manager e servizi di sistema.

### 36.2 Manifest applicativo

Il manifest NOVA dovrà poter descrivere almeno:
- identificatore univoco e nome visualizzato;
- versione e architetture supportate;
- entry point e tipo di esecuzione;
- dipendenze e runtime;
- firma, provenienza e hash del pacchetto;
- capability richieste e motivazione leggibile;
- risorse e dispositivi richiesti;
- associazioni file/URI;
- requisiti minimi e compatibilità;
- versione dello schema del manifest.

Le dichiarazioni del manifest non equivalgono a permessi concessi. Ogni capability deve essere valutata e concessa dal Permission Engine secondo la policy di sistema e le scelte dell'utente.

### 36.3 Formato eseguibile e compatibilità

ELF è il candidato iniziale per i binari nativi, da validare nel contesto NOVA. Non creare un formato binario proprietario senza un vantaggio misurabile.

Il formato del pacchetto e il formato dell'eseguibile sono concetti distinti. Il pacchetto NOVA può contenere binari ELF, risorse, manifest e metadati firmati.

Le applicazioni Linux restano gestite dal livello di compatibilità Linux e non ottengono automaticamente accesso alle API o ai privilegi nativi NOVA.

### 36.4 Prestazioni e comportamento

- avvio asincrono: il launcher e il Desktop Shell non devono bloccarsi durante l'avvio;
- caricamento lazy delle librerie e dei componenti non necessari;
- niente precaricamento generalizzato di tutte le applicazioni;
- cache limitate, misurabili e invalidabili;
- evitare duplicazioni di runtime e servizi quando è sicuro condividerli;
- avvio parallelo delle sole dipendenze indipendenti;
- limiti di risorse per applicazione e protezione contro fork bomb e allocazioni incontrollate;
- chiusura dei processi inattivi solo secondo policy esplicite e senza interrompere attività richieste dall'utente;
- preservare audio, rendering, download, backup e altre attività che l'utente ha esplicitamente avviato.

### 36.5 Moduli proposti

- `nova-app-manager`
- `nova-app-manifest`
- `nova-app-registry`
- `nova-app-launcher`
- `nova-app-runtime`
- `nova-app-associations`

I moduli sono una scomposizione logica: non è necessario creare tutti i crate fin dalla Milestone 0.

## 37. Service Manager — supervisione dei servizi

**Decisione approvata: supervisore modulare NOVA, con attivazione su richiesta e dipendenze dichiarate.**

### 37.1 Responsabilità

Introdurre `nova-service-manager` e un sistema di supervisione che:
- avvii i servizi in base a dipendenze e livelli di disponibilità;
- supporti l'attivazione su richiesta;
- monitori stato, heartbeat, consumi e tempi di risposta;
- gestisca arresto e riavvio controllati;
- applichi timeout e limiti di risorse;
- impedisca cicli infiniti di crash e riavvio;
- registri errori e motivi di arresto;
- notifichi i servizi dipendenti quando una dipendenza non è disponibile;
- supporti versionamento delle interfacce IPC e migrazioni controllate.

### 37.2 Attivazione su richiesta

Adottare un meccanismo concettualmente simile alla socket activation dove appropriato: il punto di ingresso può essere pronto a ricevere una richiesta e avviare il servizio responsabile soltanto quando necessario.

L'attivazione su richiesta non deve introdurre latenze eccessive nelle funzioni interattive. I servizi critici o necessari al funzionamento di base devono rimanere attivi.

### 37.3 Politiche di affidabilità

- riavvio automatico solo per servizi dichiarati riavviabili;
- backoff progressivo e soglia massima di tentativi;
- circuit breaker o modalità degradata dopo crash ripetuti;
- dipendenze con timeout e comportamento di fallback;
- nessun riavvio cieco di servizi che controllano hardware o stato non recuperabile;
- gestione esplicita di aggiornamento, arresto, sospensione e ripresa;
- log strutturati con limiti di spazio e senza segreti.

### 37.4 Moduli proposti

- `nova-service-manager`
- `nova-service-supervisor`
- `nova-service-registry`
- `nova-service-activation`
- `nova-service-monitor`

Il sistema deve evitare sia l'accumulo di servizi inutili sia l'arresto aggressivo di componenti che servono per reattività, sicurezza o attività dell'utente.

## 38. Identità, account e autorizzazioni

**Decisione approvata: modello ibrido basato su utenti e gruppi, capability e sandbox.**

### 38.1 Identità

Il sistema deve supportare:
- account standard;
- account amministratore;
- più utenti sullo stesso dispositivo;
- sessioni indipendenti;
- account ospite temporaneo e limitato;
- blocco e disconnessione della sessione;
- autenticazione con password;
- biometria opzionale quando supportata dall'hardware e dal sistema.

L'identità dell'utente non deve essere confusa con le autorizzazioni di ogni singola applicazione.

### 38.2 Capability e autorizzazioni

Le capability restano il meccanismo granulare per concedere accesso a oggetti e risorse. L'utente e i gruppi forniscono il contesto di identità e le policy generali.

Principi:
- privilegi minimi;
- concessione esplicita e motivata;
- capability non falsificabili;
- revoca e scadenza quando tecnicamente applicabili;
- autorizzazioni temporanee per accessi sensibili;
- separazione tra privilegi amministrativi e privilegi dell'applicazione;
- audit locale delle operazioni sensibili;
- richieste di autorizzazione comprensibili e non ripetitive senza motivo.

### 38.3 Risorse protette

Le autorizzazioni granulari includono, ove applicabile:
- file e cartelle;
- rete e socket;
- microfono e fotocamera;
- acquisizione schermo e registrazione;
- clipboard;
- posizione;
- USB e dispositivi rimovibili;
- GPU e dispositivi speciali;
- credenziali e NOVA Vault;
- notifiche e avvio in background.

### 38.4 Amministrazione sicura

Un amministratore può installare software esterno e gestire il dispositivo, ma:
- l'installazione non disabilita automaticamente la sandbox;
- le applicazioni esterne mantengono il profilo di isolamento assegnato;
- le richieste di privilegi sono esplicite e tracciabili;
- le protezioni fondamentali del kernel non possono essere disabilitate silenziosamente da una normale applicazione;
- le operazioni amministrative critiche richiedono un percorso di autorizzazione separato e verificabile.

### 38.5 Moduli proposti

- `nova-identity`
- `nova-session-manager`
- `nova-account-manager`
- `nova-capability`
- `nova-permission-engine`
- `nova-authentication`

Questa sezione estende e integra le decisioni già approvate in REV3 su processi, capability e sandbox; non le sostituisce.

## 39. Installer grafico e deployment del sistema

**Decisione approvata: installer grafico NOVA con deployment atomico del sistema.**

### 39.1 Esperienza di installazione

L'installer NOVA dovrà essere originale, accessibile e guidato. Dovrà offrire:
1. lingua, tastiera e fuso orario;
2. rilevamento hardware e indicazione delle compatibilità;
3. selezione del disco e gestione delle partizioni;
4. opzione di cifratura del disco, se supportata;
5. creazione dell'utente iniziale;
6. configurazione rete;
7. selezione delle opzioni iniziali;
8. installazione e verifica;
9. riavvio e configurazione iniziale del desktop.

Prevedere una modalità avanzata per la gestione manuale delle partizioni e delle opzioni. L'installer non deve sovrascrivere dischi o partizioni senza una conferma chiara e riepilogo delle operazioni distruttive.

### 39.2 Deployment atomico

Il sistema installato deve essere distribuito come immagine o insieme coerente di componenti verificati, con separazione tra sistema di base e dati/configurazioni dell'utente.

A/B o una tecnologia equivalente restano candidati. La scelta concreta deve valutare:
- spazio richiesto;
- filesystem e supporto snapshot;
- compatibilità con il bootloader;
- verifica delle immagini;
- rollback;
- aggiornamento del bootloader e dei componenti critici;
- gestione delle migrazioni;
- comportamento in caso di alimentazione interrotta.

### 39.3 Sicurezza e recovery

- verifica delle firme prima dell'installazione;
- verifica dell'integrità dei componenti;
- chiavi di sviluppo separate da quelle di release;
- recovery media;
- protezione contro downgrade non autorizzati, con percorso di recupero legittimo;
- conferma prima di operazioni distruttive;
- diagnostica in caso di installazione fallita.

### 39.4 Aggiornamenti

Confermare e dettagliare il modello atomico già approvato:
1. download firmato;
2. verifica firma, integrità e compatibilità;
3. preparazione della nuova versione in slot/ambiente inattivo;
4. verifica dei componenti e dei metadati;
5. selezione della nuova versione al riavvio;
6. avvio in modalità di prova;
7. health check dei servizi essenziali;
8. commit oppure rollback.

Ulteriori requisiti:
- aggiornamenti di sicurezza prioritari;
- pianificazione da parte dell'utente;
- download in background con limiti di rete;
- note di rilascio consultabili;
- aggiornamenti delle applicazioni separati da quelli del sistema;
- nessun riavvio forzato durante una sessione attiva;
- notifiche chiare quando è necessario riavviare;
- rollback che non sovrascriva dati personali.

### 39.5 Moduli proposti

- `nova-installer`
- `nova-deployment`
- `nova-update`
- `nova-update-verifier`
- `nova-recovery`
- `nova-boot-health`

## 40. NOVA System Orchestrator

**Decisione approvata come direzione architetturale: livello di coordinamento tra i manager, senza concentrare in un singolo servizio tutti i privilegi.**

### 40.1 Scopo

Il NOVA System Orchestrator coordina i flussi tra:
- Application Manager;
- Service Manager;
- Resource Manager;
- Permission Engine;
- Process Manager;
- Package Manager;
- sessione desktop.

Non deve sostituire questi componenti né diventare un punto unico con accesso illimitato al sistema.

### 40.2 Esempio di avvio applicazione

1. Il Desktop Shell invia una richiesta di avvio.
2. L'Application Manager identifica e verifica l'applicazione.
3. Il Permission Engine valuta il profilo e le capability.
4. Il Resource Manager valuta i limiti e le risorse disponibili.
5. Il Service Manager attiva le dipendenze necessarie.
6. Il Process Manager crea il processo con il profilo di isolamento richiesto.
7. L'applicazione comunica il proprio stato al Desktop Shell.
8. I manager monitorano separatamente il proprio dominio.

### 40.3 Vincoli

- interfacce IPC versionate e convalidazione degli input;
- privilegi separati per ciascun servizio;
- nessun accesso diretto dell'Orchestrator a memoria kernel o chiavi;
- nessuna facoltà di concedersi capability;
- policy deterministiche applicate dai componenti autorizzati;
- gestione di timeout, servizi indisponibili e modalità degradata;
- telemetria disattivata per impostazione predefinita e nessuna trasmissione automatica di dati personali.

### 40.4 Prestazioni

L'Orchestrator deve coordinare eventi e richieste senza diventare un passaggio seriale obbligatorio per ogni operazione ordinaria. Usare IPC asincrono, batching dove utile, cache di metadati non sensibili e percorsi diretti autorizzati per operazioni ad alta frequenza.

## 41. NOVA Performance Engine

**Direzione approvata dall'utente: sviluppare un sistema di gestione delle prestazioni integrato, adattivo, leggero e misurabile.**

### 41.1 Obiettivo

NOVA deve adattare l'uso delle risorse al carico reale e alle intenzioni dell'utente, garantendo reattività senza sprechi. Non deve mantenere processi, cache o servizi attivi soltanto per apparire più veloce.

Il Performance Engine coordina le politiche di prestazione con lo Scheduler ibrido e il Resource Manager già approvati. Non sostituisce lo scheduler del kernel e non ottiene privilegi autonomi.

### 41.2 Domini gestiti

- CPU: classi di priorità, affinità, bilanciamento e topologia;
- RAM: pressione memoria, reclaim, cache e limiti per processo;
- GPU: code, memoria, selezione del dispositivo e carichi grafici;
- I/O: priorità e limiti per disco e dispositivi;
- rete: gestione dei trasferimenti e limiti configurabili;
- energia: profili, stati di alimentazione e comportamento su batteria;
- desktop: latenza input, compositing, frame pacing e fluidità;
- servizi: attivazione su richiesta e riduzione del lavoro inattivo.

### 41.3 Profili operativi

Confermare e integrare i profili già proposti:
- **Balanced:** predefinito, equilibrio tra reattività, consumo e rumore termico;
- **Efficiency:** riduzione dei consumi e attività in background non urgente;
- **Performance:** maggiore reattività e capacità di sostenere carichi elevati;
- **Gaming:** protezione della latenza e del carico grafico durante il gioco;
- **Creative:** priorità a carichi audio/video, rendering e applicazioni creative;
- **Development:** supporto a build, test, debugger, container/VM dove disponibili.

I profili sono policy configurabili, non promesse di prestazioni. Devono rispettare i limiti termici, elettrici e di sicurezza dell'hardware.

### 41.4 Regole di comportamento

- priorità alle attività interattive senza causare starvation;
- protezione delle attività esplicitamente avviate dall'utente;
- nessuna terminazione automatica di download, audio, backup o rendering per un semplice risparmio;
- gestione della pressione RAM prima di arrivare a condizioni critiche;
- cache proporzionate alla memoria disponibile e liberabili;
- evitare precaricamento aggressivo e duplicazione di servizi;
- riduzione delle animazioni e degli effetti quando il sistema è sotto pressione, secondo preferenze e accessibilità;
- mantenere il sistema utilizzabile anche senza accelerazione GPU;
- considerare sistemi eterogenei big.LITTLE e dispositivi alimentati a batteria;
- limiti e quote per i servizi di sicurezza, senza ritardare controlli critici.

### 41.5 AI e controllo deterministico

L'AI può analizzare dati locali autorizzati, spiegare colli di bottiglia e suggerire un profilo o una modifica. Non può:
- modificare direttamente priorità kernel o policy privilegiate;
- terminare processi autonomamente;
- disattivare servizi di sicurezza;
- ignorare limiti termici o di alimentazione;
- inviare dati di utilizzo al cloud senza consenso esplicito.

Le raccomandazioni passano attraverso policy deterministiche, autorizzazioni e controlli del Resource Manager. Le funzioni essenziali devono funzionare senza AI.

### 41.6 Misurazione e criteri di successo

Non fissare obiettivi assoluti non verificati prima di avere hardware di riferimento. Definire benchmark riproducibili per:
- tempo di boot;
- tempo di login e disponibilità del desktop;
- avvio a freddo e a caldo delle applicazioni;
- latenza input-to-display;
- frame time e stabilità del frame pacing;
- uso RAM idle e sotto carico;
- CPU/GPU/I/O in idle;
- consumo energetico su dispositivi supportati;
- latenza audio;
- prestazioni con più applicazioni contemporanee;
- recupero da pressione memoria e crash di servizi;
- overhead dei manager e dell'IPC.

Ogni benchmark deve specificare hardware, firmware, versione, configurazione, temperatura/stato energetico, carico e metodo di misurazione. Usare percentili e distribuzioni, non soltanto medie. Evitare regressioni nascoste dietro un singolo punteggio aggregato.

### 41.7 Moduli proposti

- `nova-performance-engine`
- `nova-performance-policy`
- `nova-resource-manager`
- `nova-power-manager`
- `nova-performance-monitor`
- `nova-performance-bench`

I moduli possono essere unificati o suddivisi in base alle dipendenze reali; evitare frammentazione prematura in molti processi.

## 42. Aggiornamento della roadmap

Le nuove aree si integrano nella roadmap senza anticipare lo sviluppo prima delle fondamenta:

- Milestone 0 — repository, toolchain, build riproducibile e CI;
- Milestone 1 — primo boot UEFI x86-64 in QEMU;
- Milestone 2 — HAL e fondamentali CPU;
- Milestone 3 — memoria;
- Milestone 4 — processi, thread e scheduler;
- Milestone 5 — IPC e servizi isolati;
- Milestone 6 — driver framework e dispositivi virtuali;
- Milestone 7 — storage e VFS;
- Milestone 8 — servizi core, identità, capability e sicurezza;
- Milestone 9 — package manager, Application Manager, Service Manager e aggiornamenti atomici;
- Milestone 10 — graphics stack, compositor, Desktop Shell e installer grafico;
- Milestone 10B — accelerazione GPU su hardware reale;
- Milestone 10C — Performance Engine, benchmark e ottimizzazione integrata;
- Milestone 11 — compatibilità Linux;
- Milestone 12 — NOVA Browser e NOVA Vault;
- Milestone 13 — porting ARM64;
- Milestone 14 — stabilizzazione, fuzzing, audit, documentazione e release.

Le milestone possono essere rifinite quando le dipendenze tecniche saranno note. L'ordine non implica che ogni modulo debba essere un processo separato.

## 43. Stato decisionale aggiornato

| Area | Stato REV4 |
|---|---|
| Application Manager ibrido | Approvato |
| ELF come candidato eseguibile iniziale | Da validare |
| Manifest NOVA | Approvato come direzione |
| Service Manager modulare | Approvato |
| Attivazione servizi su richiesta | Approvata come capacità |
| Identità utenti/gruppi | Approvata |
| Capability e sandbox | Approvate, in continuità con REV3 |
| Installer grafico NOVA | Approvato |
| Deployment atomico | Approvato, tecnologia concreta da selezionare |
| NOVA System Orchestrator | Approvato come direzione architetturale |
| NOVA Performance Engine | Approvato come direzione architetturale |
| Profili prestazionali | Approvati come obiettivo |
| Benchmark e criteri misurabili | Da definire per hardware di riferimento |
| Implementazione software | Non iniziata |
| Test su QEMU e hardware | Non eseguiti per queste nuove aree |

## 44. Registro revisioni — aggiunta REV4

### REV4 — Application lifecycle, servizi, identità, installazione e prestazioni

**Stato:** revisione documentale completata. Nessun codice NOVA OS è stato implementato da questa revisione.

Aggiunte:
- Application Manager ibrido per ciclo di vita, manifest e avvio controllato delle app;
- Service Manager modulare con supervisione, dipendenze e attivazione su richiesta;
- modello identità utenti/gruppi integrato con capability e sandbox;
- installer grafico NOVA e deployment atomico;
- NOVA System Orchestrator per coordinamento tra manager con privilegi separati;
- NOVA Performance Engine per CPU, RAM, GPU, I/O, rete, energia e reattività desktop;
- benchmark riproducibili e criteri misurabili;
- aggiornamento della roadmap e dello stato decisionale.

Decisioni da approfondire prima dell'implementazione delle milestone pertinenti:
- schema definitivo del manifest;
- ABI e protocolli IPC dei manager;
- implementazione delle sessioni e autenticazione;
- formato immagine e strategia A/B;
- tecnologia concreta per installer e deployment;
- algoritmi e policy del Performance Engine;
- hardware di riferimento e benchmark iniziali.

**Regola di versionamento confermata:** le revisioni precedenti devono essere conservate integralmente; ogni aggiornamento futuro produrrà un nuovo file REV5, REV6 e così via, partendo dalla revisione immediatamente precedente.


---

# REVISIONE 5 — NOVA AI, AUTONOMIA OFFLINE E IDENTITÀ DEI COMPONENTI

**Stato:** decisioni approvate dall'utente; specifica progettuale, non implementazione.  
**Regola di continuità:** questa revisione conserva integralmente REV4 e aggiunge le decisioni successive. REV4 rimane invariata.

## 1. Architettura NOVA AI — approvata

L'architettura NOVA AI è composta dai seguenti pilastri:

### A. NOVA Intelligence Core
Servizio coordinatore per modelli locali e, facoltativamente, modelli cloud. Gestisce richieste, moduli, risorse, caricamento dei modelli e API. Deve rimanere modulare e non diventare un componente privilegiato del kernel.

### B. NOVA Assistant
Assistente in linguaggio naturale per comandi, ricerca di file e applicazioni, apertura delle impostazioni, spiegazione degli errori e assistenza al sistema. Le automazioni operano soltanto entro le autorizzazioni concesse.

### C. NOVA Resource Advisor
Analizza CPU, RAM, GPU, I/O, consumi, applicazioni pesanti e rallentamenti. Può suggerire ottimizzazioni e profili, ma non modifica direttamente le politiche privilegiate del kernel.

### D. NOVA Security Advisor
Spiega avvisi e attività sospette, aiuta a comprendere permessi e diagnostica e suggerisce rimedi. Le decisioni di sicurezza effettive restano affidate a componenti deterministici e verificabili, non al solo modello AI.

### E. NOVA Context Engine
Gestisce il contesto AI in modo locale e controllato: preferenze, contesto dell'attività, contesto per applicazione e cronologia/interazioni AI configurabili. L'eventuale memoria locale è opzionale, trasparente e sotto il controllo dell'utente, che deve poterla consultare e cancellare.

### F. NOVA Local AI Runtime
Supporta inferenza locale, accelerazione GPU quando disponibile e fallback CPU. Gestisce più dimensioni di modello, memoria RAM e caricamento/scaricamento dinamico. Il sistema deve restare utilizzabile anche quando nessun modello è caricato.

### G. NOVA Cloud Intelligence
Servizio cloud facoltativo per modelli più potenti o attività complesse. La trasmissione di dati richiede autorizzazione esplicita e comprensibile. Non sono ammessi caricamenti automatici di documenti, cronologia, contenuti privati o altri dati personali.

### H. NOVA AI Privacy & Permissions
Controlla i permessi dei singoli moduli AI. L'accesso a file e contenuti richiede autorizzazione; password, credenziali e chiavi del NOVA Vault non sono accessibili automaticamente. L'uso del cloud deve essere chiaramente indicato e ogni autorizzazione deve poter essere revocata.

### I. NOVA AI Automation
Può assistere nell'organizzazione di file, gestione di attività, suggerimenti contestuali, routine e azioni autorizzate nelle applicazioni. Operazioni distruttive, irreversibili o sensibili richiedono conferma esplicita prima dell'esecuzione.

### J. NOVA AI Developer Platform
Fornisce API native per integrare funzioni AI nelle applicazioni NOVA, con accesso controllato ai modelli locali, eventuale uso del cloud, gestione dei permessi e delle risorse e strumenti per gli sviluppatori.

## 2. Autonomia completa del sistema — principio approvato

NOVA OS deve poter funzionare completamente anche:
- senza connessione Internet;
- senza alcun servizio AI attivo o modello caricato;
- senza account NOVA;
- senza servizi cloud o server esterni per le funzioni essenziali.

L'AI è un livello facoltativo di assistenza e miglioramento, non una dipendenza del sistema operativo. Le funzioni essenziali di avvio, accesso, gestione file, impostazioni, sicurezza locale, applicazioni installate e manutenzione locale devono continuare a funzionare offline, nei limiti delle dipendenze specifiche di ciascuna funzione.

Le funzioni che richiedono per natura una rete — ad esempio navigazione Internet, aggiornamenti online o servizi remoti — saranno ovviamente indisponibili senza connessione; ciò non deve compromettere il funzionamento locale del sistema.

Nessun account o servizio cloud deve essere obbligatorio per installare, avviare e utilizzare le funzionalità essenziali di NOVA OS.

## 3. Identità, marchio e autenticità dei componenti NOVA — principio approvato

Ogni componente ufficiale NOVA deve avere un'identità riconoscibile e coerente. Il requisito si applica a moduli AI, servizi di sistema, applicazioni native, strumenti per sviluppatori e componenti distribuiti con il sistema.

Ogni componente deve esporre, dove pertinente:
- nome ufficiale e identità visiva NOVA;
- funzione e descrizione comprensibile;
- versione e stato del componente;
- produttore/provenienza e origine del pacchetto;
- stato di firma e verifica dell'autenticità;
- permessi o capacità richiesti e concessi, quando applicabile.

Il marchio grafico non costituisce da solo una prova di autenticità. NOVA dovrà associare l'identità visiva a meccanismi tecnici di firma digitale, verifica della provenienza e integrità dei pacchetti, gestione delle chiavi e aggiornamenti verificati.

Le interfacce dovranno distinguere chiaramente componenti ufficiali NOVA, componenti di terze parti e componenti compatibili Linux. Non si dovrà attribuire il marchio ufficiale NOVA a software esterno non verificato o non pubblicato come componente ufficiale.

## 4. Regole di sicurezza e separazione dei privilegi per l'AI

- I moduli AI operano con privilegi minimi e permessi espliciti.
- L'AI non accede direttamente al kernel e non può concedersi privilegi.
- Le proposte dell'AI passano attraverso servizi e motori di policy deterministici.
- Le operazioni sensibili richiedono conferma umana quando previsto dalla policy.
- Il sistema non invia automaticamente dati personali o contenuti locali a servizi cloud.
- Il funzionamento senza AI deve essere una modalità supportata e testata, non una modalità di emergenza improvvisata.

## 5. Criteri di verifica

I test di accettazione dovranno verificare almeno che:
1. NOVA OS avvii e consenta l'accesso senza rete.
2. Le funzioni essenziali locali siano disponibili senza account e senza cloud.
3. Il sistema resti utilizzabile con tutti i servizi AI disabilitati.
4. Nessun modulo AI si avvii automaticamente se disabilitato dall'utente.
5. Le richieste cloud mostrino chiaramente quali dati saranno trasmessi e richiedano consenso.
6. I componenti ufficiali espongano identità, versione e stato di autenticità verificabili.
7. Un componente di terze parti non possa presentarsi come componente ufficiale NOVA solo imitando il marchio.
8. Le azioni sensibili dell'AI rispettino permessi, conferme e registrazione locale degli eventi pertinenti.

## 6. Registro decisioni REV5

- Approvati tutti i pilastri A–J dell'architettura NOVA AI.
- Approvato il principio di funzionamento completo del sistema senza Internet, senza account/cloud obbligatori e senza AI attiva, per tutte le funzioni che possono operare localmente.
- Approvata un'identità NOVA coerente per ogni componente ufficiale, collegata a provenienza, versione, firma e verifica tecnica; il marchio visivo da solo non è considerato prova di autenticità.
- Nessuna di queste decisioni implica che l'implementazione sia già iniziata.



---

# REVISIONE 6 — INSTALLAZIONE, DISTRIBUZIONE, RIPRISTINO E DIAGNOSTICA

**Stato:** decisioni approvate dall'utente; specifica progettuale, non implementazione.  
**Regola di continuità:** questa revisione conserva integralmente REV5 e aggiunge le decisioni successive. REV5 rimane invariata.

## 1. NOVA Installer — approvato

Installer grafico ufficiale, progettato per essere chiaro, accessibile e sicuro. Requisiti:
- installazione guidata;
- rilevamento e report dell'hardware;
- selezione del disco e gestione delle partizioni;
- modalità automatica e personalizzata;
- supporto UEFI;
- controlli preliminari di compatibilità;
- riepilogo leggibile delle modifiche prima di scrivere sul disco;
- conferma esplicita per operazioni distruttive;
- gestione degli errori senza lasciare intenzionalmente il disco in uno stato ambiguo.

L'installer dovrà distinguere chiaramente tra operazioni reversibili e potenzialmente distruttive. Non dovrà modificare partizioni o installazioni esistenti senza consenso informato.

## 2. NOVA Live Environment — approvato

Ambiente avviabile da supporto rimovibile, utilizzabile senza installare NOVA OS sul disco interno. Dovrà consentire:
- prova del desktop e delle funzioni disponibili;
- verifica preliminare di hardware, rete, audio e grafica;
- accesso agli strumenti di diagnostica e riparazione;
- recupero dei file, nei limiti delle autorizzazioni e della cifratura;
- avvio dell'installer.

Il Live Environment dovrà dichiarare quali modifiche sono temporanee e quali possono essere persistenti. La disponibilità dei driver nel Live Environment può differire da quella dell'installazione completa.

## 3. Modalità di installazione — approvate

NOVA Installer dovrà supportare:
1. **Installazione pulita:** installazione di NOVA OS come sistema principale sul disco o volume selezionato.
2. **Dual Boot:** coesistenza con un altro sistema operativo, preservando per quanto possibile le installazioni esistenti e configurando una scelta di avvio.
3. **Disco separato:** installazione su un disco distinto da quello degli altri sistemi.

Prima di procedere, l'installer dovrà mostrare dischi, partizioni, sistemi rilevati e operazioni previste. La gestione di cifratura, ridimensionamento partizioni e bootloader di terze parti dovrà essere verificata caso per caso; non si promette compatibilità universale.

## 4. NOVA Recovery — approvato

Ambiente di recupero separato dal normale avvio del sistema, avviabile quando l'installazione principale non parte o è danneggiata. Funzioni previste:
- diagnosi e riparazione dell'avvio;
- selezione e ripristino di una versione di sistema precedente;
- verifica dell'integrità di kernel, moduli e componenti;
- riparazione o reinstallazione dei pacchetti di sistema;
- recupero di file personali, se accessibili e decifrabili;
- reinstallazione del sistema con conservazione dei dati quando tecnicamente possibile.

Il Recovery Environment deve avere strumenti minimi, privilegi controllati e log locali. Le operazioni che possono sovrascrivere dati devono richiedere conferma esplicita. Le chiavi di cifratura e le credenziali non devono essere aggirate: il recupero dei dati cifrati richiede le credenziali o le chiavi legittime.

## 5. NOVA Update & Rollback — approvato

Servizio centralizzato per aggiornamenti di sistema:
- pacchetti e metadati firmati;
- verifica di firma, integrità e compatibilità prima dell'installazione;
- deployment atomico tramite A/B o meccanismo equivalente, da selezionare tecnicamente;
- separazione degli aggiornamenti del sistema da quelli delle applicazioni;
- possibilità di tornare alla versione precedente in caso di avvio o controlli di salute falliti;
- pianificazione e notifiche configurabili;
- note di rilascio e informazioni sui cambiamenti.

Gli aggiornamenti devono mantenere una via di recupero legittima. Il rollback del sistema non deve cancellare o riportare indietro automaticamente i dati personali in modo non sicuro. Migrazioni dei dati e dei formati dovranno essere versionate e progettate per compatibilità e recupero.

## 6. NOVA Backup & Restore — approvato

Sistema integrato di backup e ripristino, con:
- destinazioni locali e supporti esterni scelti dall'utente;
- backup cifrati;
- pianificazione configurabile;
- selezione di file, cartelle e impostazioni;
- ripristino selettivo o completo;
- verifica dell'integrità e indicazione della data e dell'esito dell'ultimo backup.

Il cloud non è obbligatorio e non è destinazione predefinita. Un backup deve essere distinto da snapshot e rollback di sistema: snapshot e rollback non sostituiscono una copia indipendente. Le policy di conservazione, cifratura, gestione delle chiavi e avvisi per backup obsoleti devono essere definite prima della release.

## 7. NOVA System Diagnostics — approvato

Strumento locale di diagnostica per:
- hardware e firmware;
- driver e dispositivi;
- memoria e archiviazione;
- avvio e servizi;
- crash e applicazioni;
- rete;
- prestazioni, temperature e consumi, quando i sensori sono supportati.

I rapporti diagnostici sono locali per impostazione predefinita. La condivisione esterna richiede consenso esplicito, anteprima dei dati e possibilità di escludere informazioni sensibili. I log devono minimizzare segreti, credenziali e contenuti personali.

## 8. NOVA Distribution & Release Manager — approvato

Infrastruttura e procedure ufficiali per generare e distribuire:
- immagini ISO e supporti USB avviabili;
- release stabili e prerelease;
- aggiornamenti di sicurezza;
- metadati e firme digitali;
- verifiche d'integrità;
- note di rilascio;
- matrice di hardware e funzionalità supportate.

Canali approvati:
- **Stable:** versione raccomandata per l'uso quotidiano.
- **Beta:** anteprime per utenti che accettano possibili difetti.
- **Developer:** build e strumenti per sviluppo e test.

Il passaggio tra canali deve essere esplicito e documentato. Il ritorno a un canale più stabile può richiedere una reinstallazione o una transizione specifica se le versioni non sono compatibili; non va promessa una retrocessione senza perdita in ogni circostanza.

## 9. Requisiti trasversali di sicurezza e affidabilità

- Tutte le immagini e gli aggiornamenti ufficiali devono essere verificabili tramite firme e hash autenticati.
- Le chiavi di firma devono avere una procedura di protezione, rotazione e revoca.
- L'installer deve proteggere da selezioni accidentali del disco e rendere esplicite le operazioni distruttive.
- Recovery e Live Environment devono poter operare offline per le funzioni locali.
- Backup e diagnostica non devono inviare dati automaticamente.
- Il ripristino deve preservare, per quanto possibile e senza compromettere l'integrità, i dati dell'utente.
- L'hardware non supportato deve essere segnalato chiaramente, senza fingere una compatibilità completa.
- Le procedure di rilascio devono essere riproducibili e testate.

## 10. Criteri di verifica

I test di accettazione dovranno verificare almeno:
1. avvio del Live Environment da USB su configurazioni dichiarate supportate;
2. rilevamento corretto dei dischi e riepilogo delle operazioni dell'installer;
3. protezione da modifiche distruttive senza conferma;
4. installazione pulita su configurazione supportata;
5. scenari Dual Boot e installazione su disco separato nella matrice hardware dichiarata;
6. avvio di NOVA Recovery anche quando l'avvio principale fallisce;
7. rollback dopo un aggiornamento fallito;
8. verifica delle firme e rifiuto di immagini o aggiornamenti non validi;
9. backup cifrato e ripristino selettivo verificato;
10. assenza di trasmissione automatica dei rapporti diagnostici;
11. corretto comportamento dei canali Stable, Beta e Developer;
12. funzionamento offline delle funzioni locali di Live e Recovery.

## 11. Registro decisioni REV6

- Approvato NOVA Installer grafico.
- Approvato NOVA Live Environment.
- Approvate installazione pulita, Dual Boot e installazione su disco separato.
- Approvato NOVA Recovery indipendente dal normale avvio.
- Approvati NOVA Update & Rollback, con scelta tecnica A/B o equivalente ancora da finalizzare.
- Approvato NOVA Backup & Restore locale/cifrato, senza dipendenza obbligatoria dal cloud.
- Approvato NOVA System Diagnostics con rapporti locali per impostazione predefinita.
- Approvato NOVA Distribution & Release Manager.
- Approvati i canali Stable, Beta e Developer.
- Nessuna di queste decisioni implica che l'implementazione sia già iniziata.


---

# REVISIONE 7 — VERSIONAMENTO, EDIZIONI E CICLO DI VITA

**Stato:** decisioni approvate dall'utente; specifica progettuale, non implementazione.  
**Regola di continuità:** questa revisione conserva integralmente REV6 e aggiunge le decisioni successive. REV6 rimane invariata.

## 1. Sistema di versionamento — approvato

Formato di riferimento: `NOVA OS MAJOR.MINOR.PATCH`.

- **MAJOR:** cambiamenti principali, nuove generazioni della piattaforma o modifiche che possono richiedere migrazioni importanti.
- **MINOR:** nuove funzionalità e miglioramenti compatibili secondo la politica delle API.
- **PATCH:** correzioni, aggiornamenti di sicurezza e manutenzione senza nuove funzionalità di rilievo.

La politica dovrà documentare le eccezioni, le migrazioni e la compatibilità dei componenti. Il numero di versione non sostituisce la verifica di firma e provenienza.

## 2. Edizioni ufficiali — approvato

La prima distribuzione pubblica avrà una sola edizione desktop ufficiale, modulare e configurabile. Le funzionalità saranno abilitate o installabili in base alle capacità hardware, ai permessi e alle scelte dell'utente, senza frammentare prematuramente il prodotto in edizioni differenti.

Edizioni dedicate a workstation o dispositivi professionali potranno essere valutate in futuro, sulla base di esigenze reali, supporto hardware e sostenibilità della manutenzione. Non fanno parte dell'impegno iniziale.

## 3. Canali di rilascio — approvati

Sono confermati i tre canali:
- **Stable:** versione raccomandata per l'uso quotidiano.
- **Beta:** funzionalità e release in verifica, con possibili difetti dichiarati.
- **Developer:** build frequenti e strumenti destinati allo sviluppo e al test.

La selezione del canale è esplicita e visibile. Il cambio di canale deve spiegare eventuali incompatibilità e condizioni per il ritorno a un canale più stabile.

## 4. Classificazione degli aggiornamenti — approvata

NOVA Update distinguerà:
- aggiornamenti di sicurezza;
- correzioni di bug;
- aggiornamenti delle applicazioni;
- aggiornamenti dei driver e firmware, ove supportati e verificati;
- nuove funzionalità;
- aggiornamenti principali del sistema.

Ogni aggiornamento dovrà indicare categoria, versione, dimensione quando disponibile, requisiti, impatto previsto e possibilità di rollback. Gli aggiornamenti firmware richiedono procedure specifiche, controlli di compatibilità e percorsi di recupero adeguati.

## 5. Supporto delle versioni — approvato come principio

Le release principali Stable avranno una politica di supporto esteso, con:
- aggiornamenti di sicurezza durante il periodo dichiarato;
- manutenzione e correzioni secondo criteri pubblicati;
- date di fine supporto comunicate con anticipo;
- guida per migrare a una versione ancora supportata;
- documentazione delle versioni e dei problemi noti.

La durata precisa del supporto, la frequenza delle release e gli impegni temporali saranno definiti prima della prima release pubblica, in base alla capacità effettiva del progetto. Non si promettono periodi non sostenibili.

## 6. Compatibilità tra versioni — approvata

Le API pubbliche NOVA saranno versionate e documentate. L'obiettivo è preservare la compatibilità delle applicazioni native entro le finestre di supporto dichiarate.

Requisiti:
- versioni API esplicite;
- politiche di deprecazione e rimozione annunciate;
- strumenti di compatibilità e diagnostica per gli sviluppatori;
- test automatici per applicazioni e librerie;
- runtime modulari;
- migrazioni guidate quando una modifica incompatibile è inevitabile.

La compatibilità non sarà illimitata: le applicazioni dovranno dichiarare le versioni e le capacità richieste e il sistema dovrà comunicarne chiaramente l'eventuale incompatibilità.

## 7. Politica degli aggiornamenti automatici — approvata

L'utente potrà scegliere tra:
1. aggiornamenti automatici;
2. notifica e installazione manuale;
3. installazione automatica dei soli aggiornamenti di sicurezza, secondo la policy configurata.

Le operazioni che richiedono riavvio dovranno essere comunicate chiaramente e pianificate nel rispetto delle attività dell'utente. Gli aggiornamenti critici avranno priorità e avvisi adeguati, ma non dovranno aggirare silenziosamente le protezioni, le conferme necessarie o i meccanismi di recupero.

Il comportamento offline deve essere chiaro: il sistema può installare aggiornamenti già scaricati e verificati, ma non può recuperare nuove release senza una connessione o un supporto locale che le contenga.

## 8. Identità e metadati delle release — approvati

Ogni release ufficiale dovrà pubblicare:
- numero di versione;
- eventuale nome in codice;
- data di pubblicazione;
- note di rilascio;
- hash e firma digitale verificabili;
- matrice hardware e funzionalità supportate;
- problemi noti;
- canale di distribuzione;
- stato e durata del supporto.

Le immagini, i pacchetti e gli aggiornamenti devono essere riconducibili a una release autentica. Hash non autenticati, da soli, non dimostrano la provenienza.

## 9. Criteri di verifica

I test di accettazione dovranno verificare almeno:
1. corretto parsing e ordinamento delle versioni MAJOR.MINOR.PATCH;
2. distinzione tra aggiornamenti di sicurezza, patch, funzionalità e release principali;
3. selezione e transizione controllata tra Stable, Beta e Developer;
4. verifica delle firme e rifiuto di release alterate o non autentiche;
5. compatibilità delle applicazioni con le API dichiarate;
6. avvisi e comportamento corretti per API deprecate o incompatibili;
7. rispetto delle preferenze di aggiornamento automatico;
8. recupero dopo aggiornamento fallito;
9. pubblicazione dei metadati e delle date di supporto;
10. comunicazione chiara della fine del supporto e del percorso di migrazione.

## 10. Registro decisioni REV7

- Approvato il versionamento `MAJOR.MINOR.PATCH`.
- Approvata una sola edizione desktop iniziale, modulare.
- Confermati i canali Stable, Beta e Developer.
- Approvata la distinzione tra categorie di aggiornamento.
- Approvato il principio di supporto esteso per le release Stable; durata da definire prima della release pubblica.
- Approvata la compatibilità versionata delle API pubbliche e la politica di deprecazione.
- Approvate le tre modalità di aggiornamento automatico.
- Approvati i metadati e l'identità verificabile delle release.
- Nessuna di queste decisioni implica che l'implementazione sia già iniziata.


---

# REVISIONE 8 — ESPERIENZA UTENTE E IDENTITÀ VISIVA DEL DESKTOP

**Stato:** proposte A–H approvate dall'utente; specifica progettuale, non implementazione.  
**Regola di continuità:** questa revisione conserva integralmente REV7 e aggiunge le decisioni successive. REV7 rimane invariata.

## 1. Identità visiva NOVA — approvata

NOVA OS avrà un'identità visiva originale, coerente e riconoscibile, applicata al desktop, alle applicazioni native, ai componenti di sistema e agli strumenti ufficiali.

La direzione approvata è:
- estetica moderna, elegante e premium;
- gerarchia visiva chiara e interfacce pulite;
- tipografia leggibile e coerente;
- palette e simboli NOVA riconoscibili;
- effetti visivi controllati, mai a discapito di leggibilità, accessibilità o prestazioni;
- distinzione chiara tra componenti ufficiali NOVA e applicazioni di terze parti.

Logo definitivo, simbolo, palette cromatica e famiglie tipografiche restano da progettare e validare. L'identità dovrà essere originale e non una copia di sistemi operativi esistenti.

## 2. Desktop Shell — approvata

Il desktop NOVA comprenderà:
- dock personalizzabile;
- barra di sistema;
- menu applicazioni;
- gestione e anteprima delle finestre;
- desktop virtuali;
- notifiche;
- accesso rapido alle funzioni di sistema;
- widget facoltativi.

La disposizione di dock e barra potrà essere configurabile. Gli elementi essenziali dovranno restare utilizzabili anche senza widget, AI, effetti grafici o connessione Internet.

## 3. NOVA Launcher — approvato

Launcher e ricerca universale per:
- applicazioni installate;
- file e cartelle accessibili all'utente;
- impostazioni di sistema;
- comandi e azioni rapide;
- documentazione e contenuti locali indicizzati, quando l'utente abilita l'indicizzazione.

La ricerca locale deve funzionare offline. L'accesso a contenuti personali rispetta permessi, profili utente e sandbox. Eventuali risultati online o funzioni AI sono facoltativi, chiaramente distinti e soggetti a consenso.

## 4. NOVA Control Center — approvato

Pannello rapido per controllare, quando supportato dall'hardware:
- Wi-Fi e rete;
- Bluetooth;
- volume e dispositivi audio;
- luminosità e display;
- batteria e alimentazione;
- profilo prestazionale;
- privacy e permessi;
- stato degli aggiornamenti e notifiche pertinenti.

I controlli devono comunicare lo stato reale del servizio o dispositivo. Un comando non deve apparire riuscito se l'operazione è fallita o l'hardware non la supporta.

## 5. NOVA File Manager — approvato

Gestore file nativo con:
- navigazione a schede;
- ricerca;
- anteprime;
- gestione di file e cartelle;
- archivi e operazioni comuni;
- dispositivi e volumi esterni;
- collegamenti alle funzionalità NOVA Storage e NOVA Vault, nel rispetto delle autorizzazioni.

Le operazioni potenzialmente distruttive devono offrire conferme e, ove possibile, possibilità di annullamento. L'interfaccia deve indicare chiaramente errori, permessi mancanti e stato delle operazioni.

## 6. Centro notifiche — approvato

Sistema centralizzato con:
- notifiche organizzate per applicazione e priorità;
- modalità Non disturbare e regole configurabili;
- controlli per singola applicazione;
- cronologia locale configurabile;
- azioni contestuali autorizzate;
- gestione delle notifiche urgenti e di sistema.

Le notifiche non devono esporre contenuti sensibili sulla schermata di blocco senza le impostazioni appropriate. Le applicazioni non possono falsificare notifiche di sistema o attribuirsi l'identità ufficiale NOVA.

## 7. Personalizzazione — approvata

L'utente potrà personalizzare:
- tema chiaro e scuro;
- colori e accenti;
- sfondi;
- font e dimensioni;
- dock e layout;
- trasparenze ed effetti;
- animazioni e transizioni;
- disposizione degli elementi del desktop.

Le preferenze saranno salvate localmente e associate al profilo utente. Effetti e animazioni potranno essere ridotti o disattivati. La personalizzazione non dovrà compromettere la leggibilità, la sicurezza o l'accessibilità.

## 8. Accessibilità — approvata

L'accessibilità sarà parte integrante del design, non un'aggiunta successiva. Requisiti:
- lettore schermo;
- navigazione completa da tastiera;
- contrasto elevato e temi accessibili;
- ridimensionamento di testo e interfaccia;
- riduzione o disattivazione delle animazioni;
- supporto per esigenze motorie, visive e uditive;
- etichette semantiche e API accessibili per le applicazioni native.

Le funzioni essenziali del sistema e delle applicazioni ufficiali dovranno essere verificabili con tecnologie assistive.

## 9. Prestazioni e coerenza dell'esperienza

- Il desktop deve rimanere reattivo anche su hardware supportato di fascia contenuta.
- Effetti grafici, widget e animazioni devono essere opzionali e limitabili.
- Il sistema deve offrire un percorso di fallback grafico quando l'accelerazione GPU non è disponibile, nei limiti tecnici.
- Le interfacce devono mantenere coerenza tra risoluzioni, densità di pixel e configurazioni multi-monitor.
- Le applicazioni non devono bloccare la shell quando non rispondono.
- L'interfaccia essenziale deve funzionare senza AI, cloud o Internet.
- Le prestazioni saranno misurate con test ripetibili su configurazioni hardware dichiarate.

## 10. Criteri di verifica

I test di accettazione dovranno verificare almeno:
1. coerenza dell'identità visiva tra shell e applicazioni ufficiali;
2. funzionamento del desktop con effetti disabilitati;
3. launcher e ricerca locale offline;
4. rispetto dei permessi nella ricerca di file e contenuti;
5. corretta rappresentazione dello stato di rete, audio, display ed energia nel Control Center;
6. operazioni file con gestione sicura di errori e conferme;
7. controlli di privacy delle notifiche;
8. persistenza delle preferenze di personalizzazione per utente;
9. navigazione da tastiera e uso con lettore schermo;
10. scalabilità su più monitor e diverse densità di pixel;
11. isolamento dei crash delle applicazioni dalla Desktop Shell;
12. misurazione di reattività, frame pacing e uso delle risorse.

## 11. Registro decisioni REV8

- Approvata un'identità visiva NOVA originale, elegante, moderna e premium; i dettagli grafici definitivi restano da progettare.
- Approvata la struttura del Desktop Shell con dock, barra di sistema, menu applicazioni, finestre, desktop virtuali e widget facoltativi.
- Approvato NOVA Launcher con ricerca universale locale e funzioni online/AI facoltative.
- Approvato NOVA Control Center.
- Approvato NOVA File Manager.
- Approvato il Centro notifiche.
- Approvato il sistema di personalizzazione.
- Approvata l'accessibilità integrata fin dalla progettazione.
- Nessuna di queste decisioni implica che l'implementazione sia già iniziata.


---

# REVISIONE 9 — REQUISITI HARDWARE E COMPATIBILITÀ

**Stato:** proposte A–H approvate dall'utente; specifica progettuale, non implementazione.  
**Regola di continuità:** questa revisione conserva integralmente REV8 e aggiunge le decisioni successive. REV8 rimane invariata.

## 1. Architetture supportate — approvato

- **x86-64:** prima architettura di sviluppo e prima piattaforma desktop di riferimento.
- **ARM64:** seconda architettura, da introdurre dopo che le fondamenta x86-64 sono sufficientemente stabili.
- Architetture ulteriori potranno essere valutate in futuro, mantenendo HAL e componenti architetturali isolati per non compromettere le piattaforme supportate.

## 2. Requisiti hardware minimi e consigliati — approvato

NOVA definirà due profili pubblici:
- **Minimi:** consentono avvio e uso delle funzioni essenziali del sistema su configurazioni dichiarate supportate.
- **Consigliati:** mirati a un desktop fluido, multitasking, applicazioni impegnative e accelerazione grafica.

I valori precisi di CPU, RAM, spazio disco, GPU e firmware non vengono fissati in questa revisione. Saranno stabiliti attraverso prototipi, misurazioni e test su configurazioni reali. I requisiti dovranno distinguere tra installazione, Live Environment, Recovery e uso desktop completo.

## 3. Compatibilità CPU — approvato

Obiettivi:
- supporto progressivo a CPU Intel e AMD x86-64;
- supporto a processori ARM64 conformi alle piattaforme selezionate;
- rilevamento delle istruzioni e delle funzionalità CPU disponibili;
- supporto multicore e topologie CPU ibride;
- fallback quando una funzione hardware avanzata non è disponibile.

Il kernel e i componenti critici non devono assumere che tutte le CPU espongano le stesse estensioni. Le istruzioni opzionali saranno abilitate solo dopo rilevamento e verifica.

## 4. Compatibilità GPU — approvato

Strategia progressiva:
1. renderer software per bootstrap, fallback e recupero;
2. GPU virtuale QEMU per lo sviluppo e i test iniziali;
3. supporto a GPU fisiche selezionate, sulla base di driver, firmware, documentazione, licenze e test;
4. ampliamento graduale alle famiglie Intel, AMD e NVIDIA.

L'accelerazione hardware sarà dichiarata disponibile solo per le combinazioni effettivamente verificate. La matrice indicherà API, risoluzioni, monitor, accelerazione, limiti e problemi noti. Non si promette parità di funzionalità tra produttori o modelli.

## 5. Periferiche — approvato

Supporto progressivo per:
- tastiere e mouse;
- touchpad e touchscreen;
- webcam e microfoni;
- stampanti e scanner;
- dispositivi USB;
- monitor e collegamenti HDMI, DisplayPort e USB-C;
- schede audio e dispositivi Bluetooth.

Ogni classe di dispositivo dovrà avere test, livelli di supporto e documentazione dei limiti. Le funzionalità dipendenti da firmware o driver specifici saranno indicate nella matrice.

## 6. Compatibilità portatili — approvato

Particolare attenzione a:
- batteria e stima dell'autonomia;
- sospensione e ripresa;
- luminosità e controlli display;
- gestione termica e ventole, quando supportate;
- Wi-Fi e Bluetooth;
- touchpad;
- tasti funzione;
- GPU integrate e dedicate.

La sicurezza termica hardware prevale sempre sui profili prestazionali. Le funzioni di sospensione e ripresa saranno certificate per modello/configurazione, evitando promesse generiche.

## 7. Programma di certificazione hardware NOVA — approvato

Livelli:
- **NOVA Certified:** configurazione testata e pienamente supportata per le funzionalità dichiarate.
- **NOVA Compatible:** funzioni principali verificate, con eventuali limiti documentati.
- **NOVA Experimental:** supporto parziale o in fase di prova.
- **Unsupported:** configurazione non supportata ufficialmente.

La certificazione è riferita a una configurazione specifica, inclusi modello/revisione, firmware e versione driver quando rilevanti. Non implica che ogni variante commercializzata con lo stesso nome sia identica.

La matrice pubblica dovrà riportare almeno: dispositivo, revisione, firmware, versione NOVA, driver, funzionalità testate, livello e limitazioni conosciute.

## 8. NOVA Hardware Test Lab — approvato

Procedura automatizzata e ripetibile per testare:
- avvio e stabilità;
- CPU e RAM;
- GPU e accelerazione;
- Ethernet, Wi-Fi e Bluetooth;
- audio;
- sospensione e ripresa;
- temperature e consumi, quando rilevabili;
- prestazioni prolungate;
- installazione, aggiornamenti e rollback;
- compatibilità tra release.

I test devono produrre report riproducibili, distinguere test superati, falliti e non eseguibili e associare i risultati alla configurazione hardware esatta. I report non devono includere dati personali non necessari.

## 9. Strategia iniziale di validazione

La prima piattaforma di riferimento sarà x86-64 in QEMU. Dopo il boot e i servizi essenziali si passerà a configurazioni fisiche selezionate. ARM64 verrà introdotto quando HAL, boot protocol, toolchain, driver e test saranno sufficientemente maturi.

La scelta delle prime configurazioni fisiche dovrà privilegiare disponibilità, documentazione, riproducibilità dei test e possibilità di diagnosticare i problemi.

## 10. Criteri di verifica

I test di accettazione dovranno verificare almeno:
1. build e avvio x86-64 in QEMU;
2. rilevamento delle funzionalità CPU e uso sicuro dei fallback;
3. funzionamento del renderer software;
4. funzionamento del percorso GPU virtuale supportato;
5. pubblicazione di requisiti minimi e consigliati misurati;
6. verifica di periferiche su configurazioni dichiarate;
7. test di sospensione e ripresa sui portatili certificati;
8. prevalenza delle protezioni termiche sui profili prestazionali;
9. assegnazione riproducibile dei livelli di certificazione;
10. generazione dei report del NOVA Hardware Test Lab;
11. tracciabilità di firmware, driver e versione di sistema per ogni risultato;
12. comunicazione trasparente delle funzionalità non testate o non supportate.

## 11. Registro decisioni REV9

- Approvato x86-64 come prima piattaforma e ARM64 come seconda.
- Approvata la definizione di requisiti minimi e consigliati, con valori da misurare prima di pubblicarli.
- Approvato il supporto progressivo Intel/AMD x86-64 e ARM64 selezionato, con rilevamento delle funzionalità CPU e fallback.
- Approvata la strategia GPU software, QEMU e successivo hardware fisico selezionato.
- Approvato il supporto progressivo alle periferiche elencate.
- Approvata l'attenzione specifica alla compatibilità dei portatili.
- Approvati i quattro livelli NOVA Certified, NOVA Compatible, NOVA Experimental e Unsupported.
- Approvato NOVA Hardware Test Lab.
- Nessuna di queste decisioni implica che l'implementazione sia già iniziata.


---

# REVISIONE 10 — ECOSISTEMA SVILUPPATORI E APPLICAZIONI

**Stato:** proposte A–H approvate dall'utente; specifica progettuale, non implementazione.  
**Regola di continuità:** questa revisione conserva integralmente REV9 e aggiunge le decisioni successive. REV9 rimane invariata.

## 1. NOVA Developer Portal — approvato

Portale ufficiale per sviluppatori, con:
- documentazione tecnica e guide;
- download di SDK, toolchain e strumenti;
- esempi, tutorial e progetti modello;
- riferimenti alle API e alle versioni supportate;
- guide per packaging, firma, pubblicazione e aggiornamento delle applicazioni;
- note di rilascio, avvisi di sicurezza e stato delle API;
- accesso alle risorse della community e ai canali di supporto.

Il portale dovrà distinguere chiaramente documentazione stabile, beta e sperimentale. Le funzionalità online del portale non saranno necessarie per sviluppare applicazioni in locale una volta ottenuti gli strumenti.

## 2. NOVA SDK e documentazione ufficiale — approvato

NOVA SDK sarà il kit ufficiale per creare applicazioni e servizi nativi. La prima esperienza di sviluppo sarà orientata a Rust, mantenendo API e formati sufficientemente documentati per consentire l'aggiunta progressiva di altri linguaggi.

Lo SDK comprenderà:
- librerie e API native;
- strumenti di compilazione e packaging;
- manifest e dichiarazione delle capacità richieste;
- modelli di progetto;
- strumenti di test e diagnostica;
- documentazione API versionata;
- esempi per UI, file, rete, notifiche, storage e IPC autorizzato.

La documentazione dovrà indicare stabilità, versione, requisiti e deprecazioni di ogni API. Gli SDK installati dovranno poter essere usati offline.

## 3. NOVA IDE e strumenti di sviluppo — approvato

NOVA offrirà un ambiente di sviluppo ufficiale o un'integrazione di riferimento, con:
- editor e gestione progetti;
- integrazione con Cargo e toolchain Rust;
- build e packaging;
- debugger;
- profiler CPU, memoria e GPU quando supportata;
- visualizzazione di log e diagnostica;
- test automatici;
- verifica di manifest, permessi e sandbox;
- strumenti per firma e preparazione alla pubblicazione.

L'IDE potrà integrare strumenti e componenti open source maturi, evitando di riscrivere senza necessità editor, debugger o compilatori. Le integrazioni dovranno essere versionate e verificabili. Gli sviluppatori potranno usare anche strumenti esterni compatibili.

## 4. API e librerie native — approvato

NOVA fornirà API native coerenti per:
- interfaccia grafica e accessibilità;
- finestre, input e notifiche;
- file, storage e selezione dei contenuti;
- rete e comunicazione;
- audio e multimedia;
- identità, credenziali e permessi;
- processi, IPC e attività asincrone;
- GPU e rendering, secondo le capacità supportate;
- funzionalità AI facoltative e soggette a permessi.

Le API pubbliche saranno versionate, documentate e governate da una politica di compatibilità e deprecazione. L'accesso a risorse protette avverrà tramite capability e autorizzazioni esplicite, non tramite privilegi impliciti dell'applicazione.

Rust sarà il linguaggio primario iniziale. Il supporto a C/C++, Python, Java, C#, tecnologie web e altri linguaggi sarà introdotto progressivamente attraverso ABI, binding e runtime appropriati, senza promettere lo stesso livello di integrazione per tutti.

## 5. NOVA Store — processo di pubblicazione — approvato

Il NOVA Store offrirà un percorso documentato per:
- registrazione e identificazione dello sviluppatore o editore;
- invio del pacchetto e dei metadati;
- verifica tecnica, firma e provenienza;
- dichiarazione delle capacità e dei permessi richiesti;
- controlli automatici e revisione secondo il livello di rischio;
- pubblicazione, aggiornamento e ritiro;
- gestione delle versioni e delle note di rilascio.

Le applicazioni native NOVA e quelle Linux compatibili saranno chiaramente distinte. La presenza nello Store non dovrà essere presentata come garanzia assoluta di assenza di vulnerabilità; il tipo e l'esito dei controlli saranno descritti con trasparenza.

Dovrà essere possibile distribuire software anche al di fuori dello Store, nel rispetto delle policy di sicurezza e dei permessi di NOVA OS. L'utente sarà informato della provenienza e del livello di verifica.

## 6. Revisione di sicurezza delle applicazioni — approvato

Il processo di verifica comprenderà, secondo la natura e il rischio del pacchetto:
- verifica firma, integrità e provenienza;
- analisi del manifest e delle capacità richieste;
- controlli automatici e scansione di dipendenze;
- analisi statica e controlli di sicurezza;
- test in ambiente isolato;
- revisione manuale per casi ad alto rischio o privilegi speciali;
- monitoraggio di vulnerabilità e aggiornamenti;
- procedure di segnalazione e ritiro di versioni compromesse.

Le applicazioni resteranno soggette a sandbox e permessi anche se installate da un amministratore. Le autorizzazioni devono essere comprensibili e revocabili. Nessuna revisione può garantire sicurezza assoluta: NOVA dovrà comunicare limiti e stato dei controlli.

## 7. Distribuzione e remunerazione degli sviluppatori — approvato come area di prodotto

NOVA Store dovrà poter supportare, con condizioni trasparenti:
- applicazioni gratuite;
- applicazioni a pagamento;
- acquisti o funzionalità aggiuntive, ove applicabili;
- modelli di abbonamento, se scelti dallo sviluppatore e conformi alle regole pubblicate;
- distribuzione open source e non commerciale;
- distribuzione diretta da parte degli sviluppatori.

Prima del lancio commerciale dovranno essere definite e pubblicate le condizioni economiche, le eventuali commissioni, i tempi di pagamento, le imposte e gli obblighi legali applicabili, le politiche di rimborso e le procedure per controversie e rimozione. Non vengono fissate in questa revisione percentuali o tariffe.

La distribuzione gratuita e open source non dovrà essere penalizzata da un obbligo di monetizzazione. I metodi di pagamento e gli eventuali servizi esterni dovranno rispettare sicurezza e privacy.

## 8. Programma sviluppatori e community — approvato

NOVA avrà un programma ufficiale per sviluppatori e una community con:
- documentazione e forum tecnici;
- repository di esempi e template;
- issue tracker e segnalazione bug;
- canali per feedback e proposte API;
- eventi, workshop e programmi di test;
- programma di accesso anticipato a SDK e release;
- linee guida per contributi e codice di condotta;
- processo pubblico o documentato per la gestione delle vulnerabilità.

Il contributo della community non sostituisce la revisione, i test e la responsabilità di manutenzione dei componenti ufficiali.

## 9. Principi trasversali dell'ecosistema

- Gli strumenti fondamentali di sviluppo devono essere disponibili senza abbonamento obbligatorio a servizi cloud.
- La compilazione e i test locali devono poter funzionare offline, una volta installate le dipendenze necessarie.
- Le API e i formati di packaging devono essere documentati e versionati.
- Gli sviluppatori devono poter distribuire applicazioni senza dipendere esclusivamente dal NOVA Store.
- Le applicazioni non ricevono privilegi aggiuntivi solo perché pubblicate nello Store.
- Il processo di pubblicazione deve distinguere verifica tecnica, revisione di sicurezza e approvazione commerciale.
- NOVA dovrà favorire software interoperabile e portabile, evitando lock-in non necessario.

## 10. Criteri di verifica

I test di accettazione dovranno verificare almeno:
1. installazione e utilizzo locale dello SDK;
2. creazione, compilazione, test e packaging di un'applicazione Rust di esempio;
3. uso delle API native versionate;
4. funzionamento delle guide e degli strumenti offline già installati;
5. corretta dichiarazione e applicazione dei permessi;
6. verifica di firma e provenienza dei pacchetti;
7. controlli automatici e test isolati del processo Store;
8. distinzione visibile tra applicazioni native e Linux compatibili;
9. possibilità di installare software esterno senza disabilitare la sandbox;
10. pubblicazione e aggiornamento di una versione di prova;
11. gestione di una vulnerabilità segnalata e ritiro di una release compromessa;
12. chiarezza delle condizioni commerciali prima di qualsiasi transazione.

## 11. Registro decisioni REV10

- Approvato NOVA Developer Portal.
- Approvati NOVA SDK e documentazione ufficiale, con Rust come prima esperienza di sviluppo.
- Approvato NOVA IDE o ambiente di sviluppo di riferimento, con integrazione di strumenti maturi.
- Approvate API e librerie native versionate e governate da una politica di compatibilità.
- Approvato il processo di pubblicazione delle applicazioni sul NOVA Store.
- Approvata la revisione di sicurezza proporzionata al rischio, senza garanzie assolute.
- Approvato il supporto a modelli gratuiti, a pagamento, open source e altre forme di distribuzione, con condizioni economiche da definire prima del lancio.
- Approvato il programma sviluppatori e community.
- Nessuna di queste decisioni implica che l'implementazione sia già iniziata.
---

# REV11 — Licenze, open source e governance

## 1. Obiettivo del capitolo

REV11 definisce i principi con cui NOVA OS gestirà il codice sorgente, le licenze, la governance tecnica, i contributi esterni, la sicurezza del progetto, la trasparenza, il marchio NOVA e la sostenibilità a lungo termine.

Queste decisioni stabiliscono il quadro di riferimento, ma non fissano anticipatamente licenze specifiche o strutture legali non ancora valutate.

## 2. Codice sorgente e componenti open source

NOVA OS adotterà un approccio orientato all'open source e alla verificabilità.

Principi approvati:
- rendere pubblico il codice dei componenti NOVA quando compatibile con le licenze delle dipendenze, gli obblighi legali e le esigenze di sicurezza;
- distinguere chiaramente il codice originale NOVA dal codice di terze parti e dai componenti Linux riutilizzati;
- mantenere tracciabili le modifiche apportate ai componenti esterni;
- pubblicare, dove possibile, documentazione tecnica, procedure di build e test;
- favorire build riproducibili e verifiche indipendenti;
- non presentare la sola disponibilità del codice sorgente come garanzia automatica di sicurezza.

Eventuali componenti che non possano essere pubblicati dovranno avere una motivazione documentata e non dovranno compromettere la trasparenza dell'architettura complessiva.

## 3. Licenze del kernel, dei servizi e delle applicazioni

NOVA OS dovrà usare licenze esplicite e compatibili con la distribuzione del sistema e dei suoi componenti.

Requisiti approvati:
- ogni componente dovrà indicare la propria licenza;
- le dipendenze dovranno essere registrate e sottoposte a verifica delle condizioni di redistribuzione;
- gli avvisi di copyright e gli obblighi delle licenze di terze parti dovranno essere conservati;
- dovrà essere mantenuto un inventario delle dipendenze e delle relative licenze, idealmente corredato da una distinta dei componenti software (SBOM);
- le licenze del kernel, dei servizi, degli strumenti di sviluppo, delle applicazioni e dei pacchetti dovranno essere valutate in modo coerente, senza presumere che debbano necessariamente essere tutte uguali.

**Decisioni ancora aperte:** scelta delle licenze specifiche per il codice NOVA, per i singoli componenti e per gli strumenti o le librerie distribuiti con il sistema. La scelta dovrà avvenire dopo un'analisi tecnica e legale delle conseguenze per contributi, distribuzione, compatibilità e sviluppo commerciale.

## 4. Governance e direzione tecnica

Il progetto dovrà avere una governance riconoscibile, con responsabilità e processi decisionali documentati.

Principi approvati:
- identificare chi mantiene i componenti e chi è responsabile delle decisioni tecniche;
- definire un processo per proporre, discutere, approvare o respingere modifiche architetturali;
- mantenere una distinzione tra decisioni di progetto, decisioni di implementazione e decisioni commerciali;
- documentare le decisioni tecniche rilevanti e le relative motivazioni;
- prevedere procedure per gestire conflitti, cambi di manutentore e componenti non più mantenuti;
- evitare che un singolo servizio o modulo diventi un punto di controllo privilegiato non necessario dell'intero sistema.

**Decisione ancora aperta:** forma concreta della governance, composizione degli organi o gruppi tecnici, poteri di approvazione e modalità di risoluzione delle controversie.

## 5. Contributi esterni e revisione del codice

NOVA OS dovrà consentire contributi esterni attraverso un processo ordinato e verificabile.

Requisiti approvati:
- documentare come proporre modifiche, segnalazioni e nuove funzionalità;
- richiedere revisione del codice prima dell'integrazione nei componenti ufficiali;
- applicare test automatici e controlli di qualità adeguati al componente;
- verificare licenze, provenienza e dipendenze dei contributi;
- proteggere i rami e gli artefatti ufficiali con controlli di accesso e processi di approvazione;
- registrare le modifiche e renderne consultabile la cronologia;
- definire criteri per l'accettazione, il rifiuto o la richiesta di revisione dei contributi.

Per kernel, boot, sicurezza, crittografia, gestione delle autorizzazioni e aggiornamenti, la revisione dovrà essere più rigorosa e richiedere competenze pertinenti.

## 6. Sicurezza, vulnerabilità e divulgazione responsabile

La sicurezza dovrà essere parte integrante della manutenzione del progetto.

Requisiti approvati:
- predisporre un canale ufficiale per segnalare vulnerabilità;
- definire una procedura di divulgazione responsabile, con tempi e responsabilità da stabilire;
- classificare le vulnerabilità in base a gravità, impatto e componenti interessati;
- coordinare analisi, correzioni, test e pubblicazione degli avvisi;
- pubblicare avvisi di sicurezza e note di rilascio sufficientemente chiari;
- mantenere un processo per aggiornamenti di sicurezza urgenti;
- valutare audit indipendenti e test di sicurezza, in particolare prima delle versioni stabili e per i componenti critici.

Le segnalazioni di sicurezza non dovranno essere trattate come normali richieste di funzionalità. Le informazioni tecniche sensibili potranno essere condivise inizialmente solo con i manutentori autorizzati, per ridurre il rischio prima della correzione.

## 7. Trasparenza e pubblicazione delle decisioni

Il progetto dovrà rendere comprensibili e verificabili le proprie decisioni.

Requisiti approvati:
- mantenere un registro delle decisioni architetturali e tecniche rilevanti;
- pubblicare roadmap, stato dei componenti, limitazioni note e criteri di compatibilità;
- distinguere chiaramente funzionalità implementate, sperimentali, pianificate e non supportate;
- documentare modifiche alle API, alle licenze e ai requisiti hardware;
- pubblicare note di rilascio, avvisi di sicurezza e informazioni sulle dipendenze;
- spiegare le ragioni delle modifiche importanti quando possibile.

La trasparenza non richiede la pubblicazione di segreti, credenziali, chiavi private o dettagli che aumenterebbero concretamente il rischio di attacchi prima che esista una correzione.

## 8. Marchio NOVA e identità ufficiale

Il marchio NOVA dovrà essere riconoscibile e protetto da usi ingannevoli.

Principi approvati:
- distinguere i componenti ufficiali NOVA da fork, remix, distribuzioni di terze parti e componenti compatibili;
- definire regole pubbliche per l'uso del nome, del logo e degli elementi grafici ufficiali;
- usare firme digitali, provenienza verificabile e metadati per identificare i rilasci ufficiali;
- non considerare il solo uso del marchio una prova di autenticità;
- evitare che prodotti o pacchetti non ufficiali possano essere presentati in modo fuorviante come rilasci ufficiali.

**Decisioni ancora aperte:** registrazione del marchio, titolarità legale, giurisdizioni pertinenti e testo definitivo della policy d'uso del marchio. Questi aspetti richiederanno una valutazione legale prima della distribuzione pubblica.

## 9. Indipendenza e sostenibilità a lungo termine

NOVA OS dovrà essere progettato per restare utilizzabile e mantenibile nel tempo, senza dipendere obbligatoriamente da un singolo fornitore o servizio remoto.

Principi approvati:
- mantenere le funzioni essenziali del sistema disponibili senza account NOVA, cloud o servizi online, secondo le decisioni già approvate;
- evitare dipendenze obbligatorie da infrastrutture proprietarie per avvio, uso locale, installazione e manutenzione essenziale;
- documentare formati, protocolli e API pubbliche;
- favorire formati aperti e procedure di esportazione dei dati;
- predisporre piani per la continuità dei componenti critici, inclusi passaggio di manutenzione e sostituzione delle dipendenze;
- valutare sostenibilità economica, manutenzione, infrastrutture di build e distribuzione senza compromettere i principi di privacy e autonomia;
- evitare che la sostenibilità dipenda da raccolta dati non necessaria o telemetria attiva per impostazione predefinita.

Le eventuali offerte commerciali, i servizi opzionali e i programmi di supporto dovranno restare distinti dalle funzioni essenziali del sistema.

## 10. Criteri di verifica

Prima di una distribuzione pubblica, NOVA OS dovrà poter dimostrare almeno:
- inventario aggiornato delle dipendenze e delle licenze;
- assenza di componenti distribuiti senza una base di licenza verificata;
- processo documentato di revisione e approvazione del codice;
- canale e procedura per la segnalazione delle vulnerabilità;
- registro delle decisioni tecniche principali;
- distinzione verificabile tra rilasci ufficiali e non ufficiali;
- documentazione dei componenti critici e dei relativi manutentori;
- possibilità di installare e usare le funzioni essenziali senza dipendenza obbligatoria da cloud o account.

## 11. Stato delle decisioni

Tutti gli otto ambiti del capitolo sono approvati come principi e requisiti di progetto:
A. Codice sorgente e componenti open source.
B. Licenze del kernel, dei servizi e delle applicazioni.
C. Governance e direzione tecnica del progetto.
D. Contributi esterni e revisione del codice.
E. Sicurezza, vulnerabilità e divulgazione responsabile.
F. Trasparenza e pubblicazione delle decisioni.
G. Marchio NOVA e protezione dell'identità ufficiale.
H. Indipendenza e sostenibilità a lungo termine.

Restano da deliberare in fasi successive le scelte specifiche indicate come aperte. L'approvazione dei principi non equivale alla selezione di una licenza, alla costituzione di un ente o alla registrazione legale del marchio.

## 12. Registro revisioni

- REV11: aggiunto il capitolo Licenze, open source e governance. Il contenuto completo di REV10 è stato mantenuto integralmente come base della revisione.
---

# REV12 — Distribuzione, community e supporto agli utenti

## 1. Obiettivo

Questa revisione aggiunge i requisiti per distribuire NOVA OS, comunicare con gli utenti, gestire la community e sostenere il progetto nel tempo. I principi sono approvati; i dettagli operativi, commerciali e legali non ancora deliberati restano decisioni aperte.

## 2. NOVA Distribution

Dovrà esistere un processo ufficiale e verificabile per produrre e distribuire:
- immagini ISO o altri formati di installazione supportati;
- immagini Live avviabili da USB;
- immagini di recovery;
- aggiornamenti di sistema e pacchetti;
- release Stable, Beta e Developer già previste dalla REV7.

Ogni artefatto ufficiale dovrà avere versione, data, canale, architetture supportate, note di rilascio, hash crittografici, firme digitali, requisiti hardware, limitazioni note e stato del supporto. Le chiavi private di firma dovranno essere protette e mai incluse nei repository o nelle immagini pubbliche.

La pipeline di release dovrà essere riproducibile per quanto tecnicamente possibile, automatizzata, sottoposta a test e separata dagli ambienti di sviluppo quotidiano. La pubblicazione dovrà avvenire solo dopo controlli di integrità, provenienza, compatibilità, sicurezza e avvio.

## 3. Canali di download e autenticità

Il progetto dovrà offrire un punto ufficiale per trovare i download e le relative istruzioni. Potranno essere usati mirror per migliorare disponibilità e velocità, ma i mirror non sostituiranno la verifica crittografica.

Per ogni release dovranno essere pubblicati:
- file scaricabile;
- hash, ad esempio SHA-256;
- firma o metadata firmati;
- istruzioni di verifica per Windows, Linux e macOS quando applicabile;
- istruzioni per creare USB avviabili;
- requisiti hardware e configurazioni certificate/compatibili;
- note di rilascio, problemi noti e istruzioni di recovery.

L'utente dovrà poter distinguere il sito ufficiale, i mirror autorizzati, i fork e le distribuzioni non ufficiali. Non si dovrà mai chiedere all'utente di ignorare avvisi di firma o integrità per installare una release ordinaria.

## 4. NOVA Community

Il progetto potrà offrire spazi comunitari per:
- domande e risposte tecniche;
- supporto tra utenti;
- sviluppo di applicazioni e driver;
- discussione delle API e delle proposte architetturali;
- traduzione e documentazione;
- test di release Beta e Developer;
- segnalazione di compatibilità hardware.

La community dovrà avere codice di condotta, regole di moderazione, categorie chiare, linee guida per le segnalazioni e protezioni contro spam, abuso e divulgazione accidentale di dati personali. I canali comunitari non dovranno essere confusi con il canale riservato per vulnerabilità di sicurezza.

## 5. NOVA Support

Il supporto dovrà distinguere:
- documentazione e auto-assistenza;
- supporto comunitario;
- segnalazioni di bug;
- incidenti di sicurezza;
- eventuale supporto professionale o commerciale, se e quando sarà istituito.

Ogni richiesta dovrà poter includere versione, canale, architettura, hardware rilevante, driver, log selezionati e passaggi per riprodurre il problema. Gli strumenti di diagnostica dovranno mostrare all'utente quali informazioni stanno per essere condivise. Nessun log o diagnostico dovrà essere caricato automaticamente senza consenso esplicito.

Dovranno essere pubblicati tempi-obiettivo e ambiti di supporto solo quando il progetto avrà capacità reali per rispettarli. Non promettere SLA, tempi di risposta o assistenza 24/7 prima che siano finanziati e operativi.

## 6. Documentazione per gli utenti

La documentazione dovrà comprendere:
- requisiti e compatibilità hardware;
- download e verifica delle immagini;
- creazione del supporto USB;
- installazione pulita, dual boot e installazione su disco separato;
- avvio Live e prova del sistema;
- primo avvio, account locali e impostazioni;
- aggiornamenti, rollback e recovery;
- backup e ripristino;
- gestione di rete, Wi-Fi, Bluetooth, audio, display e periferiche;
- privacy, permessi, Vault e sicurezza;
- risoluzione dei problemi;
- accessibilità;
- disinstallazione e rimozione in sicurezza, quando applicabile.

Le guide dovranno distinguere procedure stabili da procedure sperimentali e indicare chiaramente versione e canale cui si riferiscono.

## 7. Segnalazioni, bug report e feedback

Il progetto dovrà predisporre modelli di segnalazione distinti per bug, regressioni, problemi di sicurezza, richieste di funzionalità e incompatibilità hardware.

Una segnalazione ordinaria dovrebbe includere:
- versione e canale NOVA OS;
- architettura e configurazione hardware;
- componenti/driver interessati;
- descrizione del risultato atteso e di quello osservato;
- passaggi per riprodurre il problema;
- log pertinenti, dopo revisione dell'utente;
- frequenza e gravità percepita.

Prima dell'invio, gli strumenti dovranno avvisare di rimuovere password, token, chiavi, dati personali e contenuti privati. I report di sicurezza dovranno seguire il processo riservato di divulgazione responsabile della REV11.

## 8. Aggiornamenti e comunicazioni

Ogni release dovrà essere accompagnata da note comprensibili e tecniche, con:
- nuove funzionalità;
- correzioni;
- vulnerabilità risolte e relative indicazioni;
- modifiche a driver e compatibilità;
- problemi noti;
- modifiche a API, formati o comportamenti;
- istruzioni di aggiornamento e rollback.

Gli avvisi critici dovranno avere un canale ufficiale verificabile. Le comunicazioni non dovranno richiedere telemetria obbligatoria né account cloud per le funzioni essenziali. Il sistema potrà controllare la disponibilità degli aggiornamenti secondo le impostazioni scelte dall'utente, rispettando le decisioni già approvate per privacy e modalità di aggiornamento.

## 9. Continuità del progetto

Per sostenere il progetto nel tempo dovranno essere pianificati:
- manutentori identificati per componenti critici;
- procedure di successione e trasferimento della manutenzione;
- backup e controllo degli accessi alle infrastrutture di build e release;
- rotazione e revoca delle chiavi di firma con procedure sicure;
- conservazione di sorgenti, artefatti, documentazione e metadata delle release;
- politiche di fine supporto e migrazione;
- gestione di dipendenze abbandonate;
- comunicazione preventiva dei cambiamenti incompatibili;
- risorse per build, test, mirror, firma, audit e supporto.

La sostenibilità potrà includere donazioni, sponsorizzazioni, servizi professionali o prodotti opzionali, ma nessun modello economico è qui imposto. Le funzioni essenziali e locali del sistema non dovranno dipendere obbligatoriamente da account, cloud, telemetria o pagamenti.

## 10. Criteri di verifica

Prima di una release pubblica:
- gli artefatti sono identificati e firmati;
- hash e istruzioni di verifica sono pubblicati;
- il canale ufficiale è distinguibile dai mirror e dai fork;
- la pipeline di release ha test e approvazioni;
- le note di rilascio descrivono limiti e problemi noti;
- esistono guide per installazione, aggiornamento e recovery;
- i canali per bug e vulnerabilità sono distinti;
- l'invio di diagnostica richiede consenso e anteprima;
- il ciclo di supporto e fine supporto è documentato;
- le chiavi e le infrastrutture di release hanno controlli di accesso e piani di recupero.

---

# DOCUMENTO OPERATIVO PER CLAUDE CODE
## Specifica cumulativa e istruzioni di implementazione

## 1. Scopo e autorità del documento

Questo file è la specifica cumulativa di NOVA OS destinata a guidare il lavoro di Claude Code. Contiene integralmente la specifica REV11 e aggiunge REV12, oltre alle istruzioni operative qui sotto.

La specifica descrive un progetto ambizioso e progressivo. Non significa che il sistema sia già implementato, né che tutte le decisioni tecniche siano state finalizzate. Claude Code deve trasformare i requisiti in un repository funzionante, in modo incrementale, verificabile e sicuro.

Gerarchia:
1. Decisioni esplicitamente approvate nelle revisioni cumulative.
2. Decisioni aperte indicate come tali: non inventarle né presentarle come approvate.
3. Scelte implementative reversibili: proporle, documentarle e scegliere l'opzione più conservativa compatibile con i requisiti.
4. Requisiti di sicurezza e integrità: non aggirarli per ottenere una demo.

Il documento non autorizza Claude Code a cancellare requisiti, riscrivere la storia delle revisioni o dichiarare implementato ciò che è soltanto progettato.

## 2. Regole inderogabili per Claude Code

1. Prima di modificare file, ispezionare il repository, il branch, lo stato Git, i file esistenti, le toolchain e l'ambiente. Non sovrascrivere lavoro preesistente.
2. Non cancellare, sostituire o riscrivere la specifica cumulativa. Le nuove decisioni vanno aggiunte in una nuova revisione.
3. Non creare finte implementazioni: niente funzioni vuote presentate come complete, stub dichiarati funzionanti, test disabilitati per far passare CI o output simulati spacciati per risultati reali.
4. Ogni fase deve compilare e avere test adeguati prima di iniziare la successiva, salvo dipendenze documentate.
5. Mantenere `main` compilabile e usare branch/commit piccoli e descrittivi.
6. Registrare decisioni tecniche (ADR), dipendenze, versioni, licenze e limiti.
7. Pinning della toolchain e delle dipendenze; evitare aggiornamenti automatici non revisionati.
8. Usare Rust stabile per il codice ordinario. Per componenti `no_std`/bare-metal scegliere toolchain e target verificati e documentare eventuali componenti nightly: non introdurre nightly senza necessità dimostrata.
9. Non assumere che la presenza di Rust garantisca sicurezza. Applicare review, test, fuzzing, analisi statica e audit delle dipendenze.
10. Non eseguire operazioni distruttive sul PC host, sui dischi reali o sulle partizioni dell'utente. Sviluppo e primi test esclusivamente in repository e VM/simulatori.
11. Non scrivere chiavi private, password, token o credenziali nel repository, nei log o negli artefatti.
12. Non scaricare né eseguire script remoti senza esaminare provenienza e contenuto. Preferire pacchetti ufficiali e procedure riproducibili.
13. Non copiare codice o driver Linux senza verificare licenza, provenienza, firmware, compatibilità, manutenzione e implicazioni di sicurezza.
14. Non implementare crittografia originale: usare librerie mature e mantenute, con protocolli e parametri motivati e revisionati.
15. Le funzioni AI non ricevono accesso privilegiato al kernel, password, chiavi Vault o dati personali senza autorizzazione esplicita.
16. Non inviare dati a cloud, telemetria o servizi esterni senza consenso esplicito e indicazione chiara.
17. Non promettere supporto hardware universale, compatibilità Linux universale, recupero GPU garantito o sicurezza assoluta.
18. Aggiornamenti di sistema devono essere firmati, verificati e recuperabili; mai applicare aggiornamenti non verificati alla macchina host.
19. Per ogni attività, indicare file creati/modificati, comandi eseguiti, risultati effettivi, test passati/falliti e problemi aperti.
20. Se una decisione aperta blocca una scelta architetturale irreversibile, fermarsi e chiedere approvazione; nel frattempo sviluppare interfacce e prototipi reversibili.

## 3. Ambiente iniziale approvato

Macchina di sviluppo dell'utente:
- Windows 10/11.
- Visual Studio Code.
- WSL2 con Ubuntu come ambiente Linux di sviluppo raccomandato.
- Rust e Cargo.
- Git.
- QEMU per emulazione x86-64.
- OVMF per firmware UEFI virtuale.
- GDB e strumenti di ispezione.
- NASM, xorriso e mtools quando necessari alla generazione di immagini.

L'ambiente deve restare isolato. Nessun primo test deve modificare il bootloader, le partizioni o il firmware del PC fisico.

Prima di installare o aggiornare strumenti, rilevare le versioni già presenti e documentare i requisiti. Non dare per scontato che WSL, Ubuntu o le dipendenze siano installati.

## 4. Struttura iniziale del repository

La struttura iniziale è una proposta organizzativa, da adattare con ADR quando la modularità reale lo richiede:

```text
nova-os/
├── .github/
│   └── workflows/
├── boot/
├── kernel/
├── crates/
├── drivers/
├── services/
├── userland/
├── apps/
├── docs/
│   ├── architecture/
│   ├── decisions/
│   ├── security/
│   ├── hardware/
│   └── development/
├── scripts/
├── tests/
├── tools/
├── images/
├── Cargo.toml
├── rust-toolchain.toml
├── rustfmt.toml
├── clippy.toml
├── README.md
├── CONTRIBUTING.md
├── SECURITY.md
├── LICENSES/
└── .gitignore
```

Non creare decine di crate vuoti solo per riempire la struttura. Aggiungere ciascun crate quando esiste una responsabilità concreta, un'API e un test.

Nomi di crate già proposti nella specifica:
- `nova-kernel`
- `nova-scheduler`
- `nova-memory`
- `nova-process`
- `nova-ipc`
- `nova-interrupts`
- `nova-security-core`
- `nova-hal` con moduli architetturali
- moduli NOVA Vault elencati nella REV11.

I nomi sono convenzioni di progetto proposte; verificare collisioni, necessità e organizzazione Cargo prima di fissarli.

## 5. Processo di lavoro richiesto

Per ogni fase Claude Code deve seguire questo ciclo:

1. **Analisi:** leggere specifica, codice e dipendenze.
2. **Piano:** elencare obiettivo, file, rischi, dipendenze e criteri di accettazione.
3. **Implementazione minima:** costruire il più piccolo risultato reale che soddisfa il requisito.
4. **Test:** unit test, integration test, test in VM e controlli statici pertinenti.
5. **Verifica indipendente:** esaminare errori, warning, sicurezza, licenze e regressioni.
6. **Documentazione:** aggiornare README, guide e ADR.
7. **Checkpoint:** riepilogare risultati e chiedere approvazione prima di decisioni irreversibili o del passaggio a una fase con scelte aperte.

Non dichiarare una fase completata se i suoi criteri di accettazione non sono verificati.

## 6. Roadmap di implementazione dettagliata

### Fase 0 — Fondazioni e ambiente

Obiettivi:
- verificare Windows, WSL2 e Ubuntu;
- installare o verificare Git, Rust, Cargo, QEMU, OVMF, GDB e strumenti immagine;
- configurare Visual Studio Code con WSL e rust-analyzer;
- creare repository Git e struttura minima;
- configurare toolchain e dipendenze con versioni riproducibili;
- predisporre script di build, test e avvio VM;
- predisporre CI per controlli host-side.

Deliverable:
- repository inizializzato;
- README per configurazione Windows/WSL;
- script di controllo prerequisiti;
- toolchain pinning;
- CI minima;
- documentazione di build e test.

Criteri di accettazione:
- un nuovo ambiente può seguire le istruzioni e preparare gli strumenti;
- `cargo fmt --check`, `cargo clippy` dove applicabile e i test host-side funzionano;
- nessuna dipendenza da percorsi assoluti specifici della macchina;
- nessuna modifica al sistema host oltre agli strumenti esplicitamente installati.

### Fase 1 — Primo avvio UEFI in QEMU

Obiettivi:
- realizzare un'applicazione UEFI minima in Rust;
- produrre un eseguibile EFI valido per x86-64;
- creare una ESP FAT per la VM;
- usare OVMF e QEMU per avviare l'immagine;
- mostrare un messaggio di avvio identificabile come NOVA OS;
- raccogliere log e documentare il processo.

Nota architetturale: un'applicazione UEFI non è ancora il kernel NOVA. È il primo stadio verificabile della catena di boot. Distinguere il programma UEFI, il bootloader futuro e il kernel.

Criteri:
- QEMU avvia il firmware OVMF;
- il firmware trova ed esegue il programma EFI;
- il messaggio atteso appare nella console/uscita prevista;
- test e script ripetono il risultato senza intervento manuale non documentato.

### Fase 2 — Protocollo di boot e HAL

Obiettivi:
- definire il contratto fra loader e kernel;
- progettare il boot information structure versionato;
- trasferire mappa memoria, framebuffer, informazioni CPU, tabelle ACPI e moduli solo quando disponibili e validati;
- inizializzare seriale/console di debug;
- impostare GDT/IDT e gestione eccezioni secondo necessità;
- stabilire convenzioni ABI e confini `unsafe`;
- separare codice x86-64 dal codice comune.

Decisioni da documentare:
- uso e ruolo del bootloader esistente nella prima fase;
- protocollo di handoff;
- gestione framebuffer;
- allocatore iniziale e proprietà delle pagine;
- gestione delle tabelle firmware.

Non costruire un bootloader proprietario completo prima di avere un kernel minimo funzionante, salvo motivazione documentata.

### Fase 3 — Memoria

Implementare progressivamente:
- allocator fisico di pagine;
- mappa e classificazione della memoria firmware;
- allocator virtuale;
- page tables x86-64;
- heap kernel solo dopo allocator fisico e virtuale verificati;
- protezione kernel/user;
- gestione errori e diagnostica;
- test di allocazione, rilascio, allineamento e confini.

Successivamente, quando esistono processi:
- address space indipendenti;
- demand paging;
- copy-on-write;
- mmap o API equivalente;
- swap opzionale e configurabile;
- ASLR e NX quando supportati.

Non attivare funzionalità di memoria avanzate senza test di correttezza e isolamento.

### Fase 4 — CPU, interrupt e timer

Implementare:
- rilevamento feature CPU;
- inizializzazione interrupt controller;
- eccezioni e fault handler;
- timer monotonic e timeouts;
- separazione interrupt work e deferred work;
- SMP e inizializzazione AP solo dopo stabilità del BSP;
- IPI e sincronizzazione multicore;
- topologia CPU, NUMA e core ibridi quando disponibili.

Gli handler non devono bloccare, allocare in modo non sicuro o eseguire lavoro lungo. Prevedere log e recovery per fault gestibili.

### Fase 5 — Thread, processi e scheduler

Implementare in ordine:
- primitive di contesto e thread kernel;
- code READY/WAITING e transizioni di stato;
- timer preemption;
- sincronizzazione minima;
- processi con address space separato;
- handle opachi e risorse tracciate;
- scheduler per classi Critical, Real-time/latency-sensitive, Interactive/Foreground, Background e Idle;
- fairness e prevenzione starvation;
- affinità e bilanciamento;
- quote risorse.

Profili Balanced, Performance, Efficiency, Gaming, Creative e Development sono obiettivi di sistema successivi, non priorità arbitrarie da introdurre prima che esista misurazione.

### Fase 6 — IPC e servizi isolati

Implementare:
- IPC versionato;
- autenticazione del peer;
- messaggi limitati e validati;
- timeout, backpressure e gestione peer terminato;
- trasferimento controllato di handle/capability;
- primitive event/wait;
- servizi user-space supervisionati.

Testare input malformati, peer lenti, crash, riavvio e revoca delle risorse.

### Fase 7 — Driver e dispositivi virtuali

Iniziare da dispositivi virtuali QEMU. Definire:
- driver framework;
- manifest e identificazione dispositivi;
- lifecycle e gestione errori;
- modello misto kernel-space/user-space;
- DMA e IOMMU quando disponibili;
- capability richieste;
- timeouts e restart dei driver isolati;
- matrice di compatibilità.

Non promettere supporto hardware fisico prima di avere driver e test specifici. I driver kernel-space devono essere limitati ai casi che richiedono privilegi, prestazioni o gestione interrupt non delegabile.

### Fase 8 — Storage, VFS e filesystem

Implementare:
- block device abstraction;
- VFS;
- mount manager;
- cache e I/O;
- gestione errori;
- volume manager;
- permessi e integrazione security;
- strumenti di diagnostica.

Filesystem definitivo ancora aperto. Valutare Btrfs, ext4 e altre opzioni in base a licenza, portabilità, maturità, recovery, checksum, snapshot, prestazioni e manutenzione. Non implementare un filesystem proprietario iniziale.

Snapshot e checksum non sostituiscono backup indipendenti.

### Fase 9 — Servizi core, identità e sicurezza

Implementare:
- identity users/groups;
- capability e least privilege;
- sandbox System, Standard, Restricted;
- permission engine;
- audit locale;
- service manager e dipendenze;
- process/resource quotas;
- gestione credenziali e segreti;
- firewall e rete in fasi successive.

Ogni operazione privilegiata deve essere autorizzata da policy deterministiche. L'AI può consigliare ma non autorizzare.

### Fase 10 — Networking

Seguire l'ordine approvato:
1. Ethernet.
2. Wi-Fi.
3. completamento TCP/IP (le funzioni IP minime necessarie sono prerequisito dei primi test di rete).
4. Bluetooth.
5. VPN.
6. Firewall e Network Security.
7. Network Privacy.
8. Network Performance Engine.

Stack ibrido kernel/user-space. IPv4/IPv6, TCP/UDP, DNS, DHCP, routing e socket API. Supportare WPA2/WPA3 dove hardware e driver lo consentono. DoH/DoT, VPN e isolamento per app con controlli privacy. Nessuna telemetria di rete non autorizzata.

### Fase 11 — Audio

Ordine approvato:
1. playback e recording;
2. mixer e volume per applicazione;
3. rilevamento dispositivi;
4. bassa latenza;
5. effetti e spatial audio;
6. integrazione Bluetooth e permessi.

Un driver o dispositivo audio che si disconnette non deve bloccare il desktop o il kernel. Permessi microfono granulari, indicatore d'uso e revoca.

### Fase 12 — GPU e grafica

Implementare progressivamente:
- software renderer per bootstrap e recovery;
- virtio-gpu in QEMU;
- NOVA GPU Manager e interfacce driver;
- backend di rendering valutati e testati;
- Graphics Server, Compositor e Window Manager in user-space;
- superfici isolate e autorizzazioni per screenshot/clipboard/screen capture;
- multi-monitor e scaling;
- gestione crash compositor e fallback quando possibile.

`wgpu` è candidato primario per astrazione portabile, Vulkan candidato backend, OpenGL per compatibilità. Validare effettiva compatibilità su NOVA. Non confondere API grafiche con driver GPU. Supporto GPU fisico progressivo e specifico per modello/firmware.

### Fase 13 — Desktop Shell e applicazioni native

Implementare:
- native Rust UI toolkit;
- Display Manager;
- Window Manager;
- Compositor;
- Input Manager;
- Rendering Engine;
- Font/Text Engine;
- Theme/Motion Engine;
- Accessibility Service;
- Desktop Shell;
- dock, system bar, launcher, notifiche, quick controls, virtual desktop;
- Control Center e File Manager;
- temi light/dark e personalizzazione;
- screen reader, keyboard navigation, contrasto, scaling e reduced motion.

Non privilegiare gli effetti visivi rispetto a stabilità, accessibilità e reattività. Il design definitivo del logo, palette e font resta da realizzare.

### Fase 14 — Pacchetti, applicazioni e aggiornamenti

Implementare:
- formato pacchetto nativo e manifest;
- firma e provenienza;
- dependency management;
- capability declaration;
- Application Manager;
- Service Manager;
- repository e aggiornamenti;
- installazione atomica A/B o equivalente, scelta ancora da finalizzare;
- verifica firma/integrità/compatibilità;
- trial boot, health check, commit e rollback;
- dati utente separati dall'immagine di sistema.

`.nova` è estensione provvisoria, non standard definitivo. Pacchetti Linux restano separati dal sistema base.

### Fase 15 — Installer, Live, Recovery e backup

Realizzare:
- installer grafico;
- anteprima operazioni distruttive;
- rilevamento hardware;
- installazione pulita, dual boot e disco separato;
- Live USB;
- recovery indipendente dal normale boot;
- riparazione boot e pacchetti;
- rollback;
- backup cifrato esterno e ripristino selettivo/completo;
- diagnostica locale.

Nessuna operazione di partizionamento reale senza conferma esplicita, anteprima e controlli di sicurezza.

### Fase 16 — Browser e NOVA Vault

Browser:
- riutilizzare un motore web maturo;
- valutare Servo e Chromium secondo maturità, compatibilità, licenze e manutenzione;
- process/tab isolation;
- Web Shield;
- permessi per sito;
- telemetria e sync disattivati per impostazione predefinita;
- nessun invio automatico della cronologia all'AI o al cloud.

Vault:
- password, cookie, history, sessioni e backup secondo perimetro REV11;
- master password e biometria opzionale come autorizzazione a chiave protetta;
- auto-lock 5 minuti;
- history 30 giorni;
- backup locale cifrato su supporto esterno scelto dall'utente;
- recovery key personale ad alta entropia;
- nessun cloud, telemetria o sync;
- cookie e sessioni attive esclusi dal backup v1;
- non implementare primitive crittografiche proprie;
- verificare librerie e parametri con revisione esperta.

### Fase 17 — NOVA Intelligence

Implementare solo quando permission engine, process isolation, resource management e logging sono sufficientemente maturi.

Componenti A-J approvati:
- NOVA Intelligence Core;
- NOVA Assistant;
- NOVA Resource Advisor;
- NOVA Security Advisor;
- NOVA Context Engine;
- NOVA Local AI Runtime;
- NOVA Cloud Intelligence;
- NOVA AI Privacy & Permissions;
- NOVA AI Automation;
- NOVA AI Developer Platform.

Local-first, cloud opzionale e consenso esplicito per trasmissione dati. Nessun accesso diretto al kernel, alle password o alle chiavi Vault. Suggerimenti AI passano attraverso policy deterministiche e servizi autorizzati. AI disattivabile senza compromettere il funzionamento essenziale.

### Fase 18 — ARM64

Solo dopo stabilizzazione della piattaforma x86-64:
- HAL AArch64;
- boot e firmware specifici;
- memory management;
- interrupt/timer;
- SMP;
- driver e matrice hardware;
- test su emulazione e dispositivi reali selezionati.

Non assumere che il codice x86-64 sia automaticamente portabile.

### Fase 19 — Qualità, sicurezza, release e supporto

- unit, integration, system e regression test;
- fuzzing di parser, IPC, filesystem, driver e formati pacchetto;
- static analysis e dependency audit;
- test crash/recovery/power loss;
- test aggiornamento/rollback;
- test offline, AI disabilitata e assenza account;
- performance, energia, latenza e accessibilità;
- hardware test lab e matrice pubblica;
- release signing e reproducible builds;
- governance, community, documentazione e supporto REV11/REV12.

## 7. Requisiti trasversali per tutte le fasi

### Sicurezza
- least privilege;
- capability non falsificabili e diritti limitati;
- validazione input;
- separazione kernel/user;
- mitigazioni hardware dove supportate;
- audit e logging senza segreti;
- dependency scanning;
- threat modeling per componenti critici.

### Privacy e autonomia
- funzionamento essenziale offline;
- nessun account/cloud obbligatorio;
- telemetria disattivata per default;
- diagnostica condivisa solo su consenso;
- AI opzionale;
- nessun upload automatico di file, cronologia o credenziali.

### Qualità e prestazioni
- misurare boot, login, avvio app, frame pacing, input-to-display, memoria, idle, energia e audio latency;
- non dichiarare obiettivi di performance raggiunti senza benchmark ripetibili;
- testare anche hardware di fascia bassa e fallback software;
- evitare che ottimizzazioni compromettano stabilità e sicurezza.

### Compatibilità
- x86-64 prima;
- ARM64 dopo;
- livelli NOVA Certified, NOVA Compatible, NOVA Experimental, Unsupported;
- documentare modello, revisione, firmware, driver, versione e funzioni testate.

## 8. Decisioni aperte da non inventare

Claude Code deve mantenere un registro delle decisioni aperte e non trasformare candidati in decisioni approvate. Tra queste:
- filesystem iniziale definitivo;
- bootloader e protocollo finale;
- algoritmo preciso dello scheduler;
- ABI e dettagli syscall;
- revoca capability definitiva;
- filesystem e strategia A/B definitiva;
- backend grafici e GPU supportate;
- motore browser definitivo;
- licenze precise per kernel e componenti;
- governance legale e tecnica;
- registrazione e titolarità del marchio;
- requisiti hardware numerici;
- supporto e durata esatta delle release;
- modelli AI e runtime;
- termini commerciali dello Store e servizi professionali;
- struttura, strumenti e SLA del supporto.

Per ciascuna decisione: descrivere alternative, pro/contro, impatto, rischi, compatibilità, licenze, costo di manutenzione e reversibilità; poi richiedere approvazione quando la decisione è strategica o irreversibile.

## 9. Documentazione e artefatti richiesti

Mantenere aggiornati:
- README e guida ambiente Windows/WSL;
- architettura generale;
- diagrammi di boot, kernel, IPC, rete, grafica, storage e sicurezza;
- ADR;
- threat model;
- SBOM e inventario licenze;
- matrice hardware;
- guide build/test/debug;
- runbook QEMU;
- procedure release, firma, rollback e recovery;
- changelog;
- roadmap con stato reale.

Ogni componente deve avere: scopo, confini, API, dipendenze, privilegi, minacce, test, stato di implementazione, limiti e responsabile/manutentore.

## 10. Formato obbligatorio dei report di Claude Code

Al termine di ogni attività riportare:
1. Obiettivo affrontato.
2. Analisi iniziale del repository.
3. Decisioni prese e relative motivazioni.
4. File creati e modificati.
5. Dipendenze aggiunte e licenze.
6. Comandi eseguiti.
7. Risultati reali dei test e build.
8. Warning, errori e problemi aperti.
9. Rischi di sicurezza e limiti.
10. Stato dei criteri di accettazione.
11. Prossimo passo proposto.
12. Conferma esplicita di ciò che NON è ancora implementato.

## 11. Primo incarico da eseguire

Iniziare esclusivamente con la Fase 0.

Prima risposta di Claude Code:
- ispezionare ambiente e repository;
- identificare Windows/WSL/Ubuntu e versioni;
- verificare presenza di Rust, Cargo, Git, QEMU, OVMF, GDB e VS Code WSL;
- non installare nulla senza presentare prima un piano se l'ambiente è già configurato o se l'installazione richiede privilegi;
- proporre una struttura iniziale minima e i file di configurazione;
- predisporre controlli riproducibili e documentazione.

Non passare alla Fase 1 finché l'ambiente non è verificato e il checkpoint Fase 0 non è approvato dall'utente.

## 12. Dichiarazione sullo stato del progetto

NOVA OS è attualmente una specifica architetturale e un piano di implementazione. La presenza di questa documentazione non significa che kernel, driver, desktop, browser, Vault, AI, installer o servizi siano già stati realizzati. Ogni funzione dovrà essere dichiarata implementata solo dopo codice reale, test pertinenti e verifica documentata.

---

# Registro delle revisioni di questo documento

- REV1–REV10: contenuti storici conservati integralmente nella specifica cumulativa di base.
- REV11: licenze, open source e governance.
- REV12: distribuzione, community e supporto agli utenti; aggiunta di istruzioni operative dettagliate per Claude Code e roadmap implementativa.
---

# REV13 — Autonomia nella gestione di linguaggi, toolchain e strumenti mancanti

## 1. Obiettivo

Questa revisione aggiunge un requisito operativo esplicito: Claude Code deve gestire autonomamente l'individuazione, l'installazione e la configurazione degli strumenti tecnici necessari allo sviluppo di NOVA OS quando questi risultano mancanti.

L'obiettivo è evitare che l'utente debba individuare manualmente ogni linguaggio, compilatore, SDK, runtime, libreria, estensione, formato o programma ausiliario richiesto da una fase di sviluppo.

Questa autonomia non autorizza installazioni indiscriminate, esecuzione di codice non verificato o modifiche distruttive al computer.

## 2. Regola generale di autonomia

Durante ogni fase, Claude Code deve verificare se sono disponibili tutti gli strumenti necessari per svolgere il lavoro.

Se rileva che manca un elemento necessario, deve:
1. identificare esattamente il componente mancante e spiegare a cosa serve;
2. determinare la versione compatibile con il progetto, la toolchain già fissata e l'ambiente Windows/WSL2;
3. cercare una fonte ufficiale o un canale di distribuzione attendibile;
4. verificare provenienza, integrità, licenza e requisiti;
5. installare e configurare autonomamente il componente quando l'operazione è sicura, reversibile e consentita dai permessi disponibili;
6. registrare versione, fonte, licenza, metodo d'installazione e configurazione;
7. verificare con un comando o test reale che il componente funzioni;
8. aggiornare la documentazione e gli script di preparazione dell'ambiente;
9. continuare il lavoro della fase solo dopo aver verificato il risultato.

L'utente non deve essere costretto a scegliere o installare manualmente un linguaggio o uno strumento tecnico che Claude Code è in grado di identificare e gestire in sicurezza.

## 3. Cosa deve saper individuare e installare

La regola comprende, quando necessari:
- linguaggi di programmazione;
- compilatori e toolchain;
- interpreti e runtime;
- SDK e target di compilazione;
- linker, assembler e debugger;
- build system e generatori di progetto;
- package manager e gestori di dipendenze;
- librerie e framework;
- strumenti di formattazione, lint e analisi statica;
- estensioni di Visual Studio Code;
- emulatori, simulatori e macchine virtuali;
- firmware di emulazione, ad esempio OVMF per QEMU;
- generatori di immagini, filesystem e supporti di installazione;
- strumenti per test, fuzzing, profiling, tracing e benchmarking;
- generatori e validatori di documentazione;
- utility necessarie per creare, verificare, firmare o analizzare gli artefatti del sistema;
- strumenti necessari a elaborare formati di file specifici.

La regola si applica anche quando il progetto richiede un linguaggio diverso da Rust per un componente motivato tecnicamente. Rust resta il linguaggio principale approvato, ma Claude Code non deve presumere che ogni componente, driver, firmware, utility o dipendenza debba necessariamente essere scritto in Rust. Qualsiasi nuovo linguaggio deve essere giustificato, documentato e mantenuto sotto controllo.

## 4. Installazione autonoma: condizioni di sicurezza

Claude Code può procedere direttamente quando tutte le condizioni seguenti sono soddisfatte:
- il componente è realmente necessario;
- la fonte è ufficiale o ragionevolmente verificabile;
- la licenza è compatibile con l'uso previsto;
- la versione è compatibile con il progetto;
- l'installazione è limitata all'ambiente di sviluppo previsto, preferibilmente WSL2/Ubuntu o a un ambiente virtualizzato;
- l'operazione è reversibile o dispone di una procedura documentata di rimozione;
- non comporta modifiche distruttive a dati, partizioni, bootloader o firmware del PC host;
- non richiede la divulgazione di segreti o credenziali.

Quando possibile, preferire:
- repository ufficiali della distribuzione;
- siti ufficiali dei produttori;
- release ufficiali firmate;
- checksum e firme verificabili;
- manifest e lockfile;
- installazioni locali al progetto o all'utente;
- ambienti isolati e versioni fissate.

Non usare mirror sconosciuti, pacchetti non verificati, script casuali o repository di terze parti senza una motivazione e una verifica documentate.

## 5. Quando deve chiedere autorizzazione

Claude Code deve fermarsi e chiedere approvazione prima di:
- installare software con privilegi amministrativi su Windows o modificare impostazioni globali del sistema host;
- modificare partizioni, bootloader, firmware, Secure Boot o configurazioni di avvio del PC fisico;
- disabilitare protezioni di sicurezza o modificare firewall e antivirus;
- installare driver nel sistema host;
- installare software a pagamento o accettare licenze commerciali a pagamento;
- creare account, sottoscrizioni o servizi cloud;
- inviare dati o file a servizi esterni;
- usare credenziali, token o chiavi private;
- eseguire operazioni irreversibili o che possano compromettere dati;
- accettare licenze con obblighi legali rilevanti o incompatibili con la distribuzione prevista.

Se l'installazione richiede una password o un'autorizzazione che Claude Code non possiede, deve chiedere all'utente di completare solo quel passaggio, fornendo istruzioni precise. Non deve cercare di aggirare i permessi.

## 6. Versioni, compatibilità e riproducibilità

Ogni strumento installato deve essere registrato in una sezione documentata dell'ambiente di sviluppo, con:
- nome e funzione;
- versione esatta;
- fonte ufficiale;
- licenza;
- piattaforma e ambiente di installazione;
- comando o procedura usata;
- dipendenze;
- eventuali modifiche di configurazione;
- comando di verifica;
- procedura di aggiornamento e, se possibile, rimozione.

Le versioni devono essere fissate quando possibile. Evitare che una build dipenda implicitamente dall'ultima versione disponibile online.

Se una versione richiesta non è più disponibile, Claude Code deve valutare una versione compatibile, documentare la differenza e non aggiornare silenziosamente la toolchain fissata.

## 7. Gestione delle estensioni e degli strumenti di Visual Studio Code

Quando è necessaria un'estensione VS Code:
- identificare l'estensione corretta e il suo publisher;
- verificare che sia quella ufficiale o riconosciuta;
- controllare compatibilità e licenza;
- installarla nell'ambiente corretto, Windows o WSL, secondo il suo funzionamento;
- documentare il suo scopo e le impostazioni richieste.

Non installare estensioni dal nome simile o publisher non verificati. Non installare estensioni non necessarie.

## 8. Gestione di formati e file non supportati

Se Claude Code incontra un formato di file, un'estensione o un artefatto che non riesce a leggere, creare, convertire, validare o compilare:
1. identificare il formato e il relativo standard o specifica;
2. individuare uno strumento affidabile che lo supporti;
3. installare lo strumento se necessario e sicuro;
4. verificare il risultato con un validatore o un test indipendente, quando disponibile;
5. conservare i file sorgente e non sovrascrivere l'originale durante la conversione;
6. documentare eventuali perdite, limitazioni o incompatibilità.

Non basta rinominare un file per considerarlo convertito in un altro formato. La validità del contenuto deve essere verificata.

## 9. Gestione degli errori e alternative

Se l'installazione fallisce:
- riportare il comando eseguito e l'errore effettivo;
- non ripetere all'infinito tentativi identici;
- non disabilitare controlli di sicurezza per forzare l'installazione;
- cercare una fonte ufficiale alternativa o una versione compatibile;
- proporre una soluzione isolata, come un container o una VM, se appropriato;
- chiedere all'utente solo quando serve un'autorizzazione o una decisione che non può essere presa in sicurezza.

Non sostituire automaticamente uno strumento con un altro incompatibile senza documentare l'impatto e verificare che soddisfi i requisiti.

## 10. Criteri di verifica

Il requisito è soddisfatto quando:
- gli strumenti mancanti vengono rilevati prima della fase che li richiede;
- Claude Code identifica la versione compatibile e la fonte;
- installazione e configurazione avvengono autonomamente quando sicure e autorizzate;
- gli strumenti vengono verificati con test reali;
- versioni, fonti e licenze sono documentate;
- le operazioni privilegiate, distruttive, a pagamento o con invio dati richiedono approvazione;
- nessuna protezione del sistema host viene aggirata;
- l'ambiente può essere ricostruito seguendo la documentazione.

## 11. Aggiornamento delle istruzioni operative precedenti

Questa revisione integra e precisa le regole della sezione "Ambiente iniziale approvato", "Regole inderogabili per Claude Code", "Processo di lavoro richiesto" e "Primo incarico da eseguire" della REV12.

La richiesta di non installare strumenti senza verifica resta valida: significa che Claude Code deve prima controllare necessità, fonte, compatibilità, licenza e rischio. Dopo tali verifiche, può installare autonomamente gli strumenti mancanti quando l'operazione è sicura e non richiede un'autorizzazione dell'utente.

## 12. Stato della decisione

Approvato come requisito operativo di NOVA OS:
- Claude Code deve individuare e installare autonomamente i linguaggi, le toolchain, i runtime, gli SDK, le estensioni, le librerie e gli strumenti mancanti necessari allo sviluppo, inclusi gli strumenti per gestire formati di file richiesti.
- L'autonomia è subordinata a verifiche di sicurezza, provenienza, licenza, compatibilità e permessi.
- Le operazioni privilegiate, distruttive, a pagamento o che trasmettono dati richiedono approvazione esplicita.

## 13. Registro revisioni

- REV13: aggiunto il requisito di autonomia nella rilevazione, installazione, configurazione e verifica degli strumenti di sviluppo mancanti. REV12 e tutto il contenuto precedente sono conservati integralmente.


---

# REV14 — Direzione grafica, marchio, temi e tappe dell'interfaccia

**Stato:** decisioni approvate dal responsabile del progetto il 26 dicembre 2026; specifica progettuale, non implementazione.  
**Regola di continuità:** questa revisione conserva integralmente la REV13 e aggiunge le decisioni successive. Il file della REV13 rimane invariato.

## 1. Obiettivo

La REV8 approvava un'identità visiva originale e lasciava da progettare logo, simbolo, tavolozza e famiglie tipografiche. Questa revisione registra le scelte approvate e precisa l'ordine del lavoro grafico.

Valori, misure e file restano in `docs/design/`, così da poterli affinare senza una nuova revisione. Un cambiamento alle decisioni elencate qui richiede invece l'approvazione del responsabile del progetto.

## 2. Marchio — approvato

- Il logo NOVA OS è una N a nastro, con sfumature dal ciano al viola, orbita e stella, accompagnata dalla scritta "NOVA OS" disegnata per il progetto.
- Per le dimensioni ridotte si usa il simbolo semplificato: la N piatta, senza orbita né stella.
- I master sono i file SVG in `docs/design/branding/logo/`. Le altre immagini si generano da questi e non si modificano a mano.
- Non è adottato alcun motto.

Restano da svolgere, prima di una distribuzione pubblica, la ricerca di anteriorità su nome e simbolo e la verifica dei diritti d'uso delle immagini di riferimento. Titolarità e registrazione restano aperte, come indicato nella REV11.

## 3. Temi — approvati

NOVA OS ha un solo Design System e tre temi ufficiali:

| Tema | Modalità | Carattere |
|---|---|---|
| NOVA Pure | Chiara | Superfici bianco azzurrate, accento blu |
| NOVA Cosmic | Scura | Blu quasi nero, accenti azzurri e viola |
| NOVA Deep Blue | Scura | Blu profondo, accenti blu e ciano |

- I temi cambiano i valori, non i componenti né il loro comportamento.
- L'utente sceglie un tema chiaro e uno scuro; la modalità automatica passa dall'uno all'altro.
- La posizione del dock è un'impostazione indipendente: il tema la suggerisce senza modificare una scelta dell'utente.
- I valori sono definiti nei file di token in `docs/design/design-system/`.

## 4. Caratteri e barra superiore — approvati

- Il carattere dell'interfaccia è Noto Sans variabile, con larghezza 87,5%, distribuito con licenza SIL Open Font License 1.1. L'utente può cambiarlo, come previsto dalla REV8.
- La barra superiore presenta le voci Applicazioni, Finestre e Aiuto in tutti i temi.

## 5. Accessibilità e fedeltà ai riferimenti

- Le immagini in `docs/design/references/` definiscono la direzione artistica. In caso di conflitto prevalgono architettura, sicurezza e accessibilità.
- Il contrasto minimo è 4,5:1 per i testi e 3:1 per i bordi dei controlli, anche sopra superfici trasparenti.
- Ogni superficie trasparente ha un'alternativa opaca, da usare senza accelerazione grafica, con le trasparenze disattivate o con il contrasto elevato.
- I mockup sono contrassegnati come tali e non dimostrano che una funzione esista.

## 6. Tappe del lavoro grafico

Le tappe hanno la sigla G e non sostituiscono le Fasi della roadmap.

| Tappe | Contenuto | Stato |
|---|---|---|
| G1-G3 | Token, marchio, icone e mockup | Approvate e realizzate; restano rifiniture |
| G4-G5 | Libreria dei temi, prototipo di renderer e componenti | Rinviate alla conclusione della Fase 1; richiedono autorizzazione |
| G6 | Logo all'avvio | Dopo la Fase 2 |
| G7-G13 | Finestre, Shell, applicazioni e verifica finale | Legate soprattutto alle Fasi 12 e 13 |

Il dettaglio, con verifiche e prerequisiti, è in `docs/design/NOVA_UI_IMPLEMENTATION_STATUS.md`. Le tappe successive alla G3 non sono autorizzate da questa revisione.

## 7. Questioni aperte

- Librerie per rendering, caratteri e input: scelta da motivare con un ADR dopo i prototipi della tappa G5.
- Sfondi definitivi e varianti delle icone sotto i 24 pixel.
- Le altre questioni, fra cui roadmap e licenza del progetto, seguono il registro in `docs/decisions/README.md`: questa revisione non le modifica.

## 8. Criteri di verifica

1. I tre temi definiscono gli stessi token.
2. Le soglie di contrasto sono rispettate con una verifica ripetibile.
3. Le esportazioni del marchio si rigenerano dai master.
4. Il simbolo semplificato resta riconoscibile a 16 pixel.
5. L'interfaccia rimane utilizzabile con testo al 200%, trasparenze disattivate e animazioni ridotte.

I punti da 1 a 4 sono verificati sui file di progetto. Il punto 5 è stato provato solo per il testo, su mockup statici, e andrà verificato sull'interfaccia reale.

## 9. Registro revisioni

- REV14: approvati logo, tre temi ufficiali, carattere dell'interfaccia, voci della barra superiore, scelta di un tema chiaro e uno scuro, indipendenza del dock dal tema, assenza di motto e tappe grafiche G1-G3. REV13 e tutto il contenuto precedente sono conservati integralmente.
- Nessuna di queste decisioni implica che l'interfaccia sia già implementata.


---

# REV15 — Applicazioni in Rust e nomi della famiglia Rusty

**Stato:** regola indicata dal responsabile del progetto il 26 dicembre 2026; specifica progettuale, non implementazione.  
**Regola di continuità:** questa revisione conserva integralmente la REV14 e aggiunge le decisioni successive. Il file della REV14 rimane invariato.

## 1. Obiettivo

Fissare il linguaggio delle applicazioni proprie di NOVA OS e il modo in cui si chiamano. La regola nasce da un esempio del responsabile del progetto: la versione NOVA, migliorata e scritta in Rust, dell'app "File" di Windows si chiama RustyFiles, "e così via".

## 2. Linguaggio — approvato

- Ogni programma realizzato dal progetto e distribuito con NOVA OS è scritto in Rust.
- Per questi programmi la regola è più stretta di "Rust come linguaggio principale" (cap. 1.2 e 2): un altro linguaggio non è un'alternativa ordinaria.
- Restano valide le parti che la specifica già ammette: Assembly per l'avvio e per le operazioni legate all'architettura (cap. 1.2).

Non sono programmi del progetto, e quindi la regola non si applica:

- le applicazioni Linux eseguite tramite il livello di compatibilità (cap. 15);
- le applicazioni di terze parti, comprese quelle create con lo SDK in altri linguaggi (REV10, cap. 4);
- gli strumenti usati per sviluppare NOVA OS, che non fanno parte del sistema (REV13).

Questo confine è un'interpretazione della regola, non una richiesta esplicita, e si considera confermato con l'approvazione di questa revisione.

## 3. Nomi — approvati

- La versione NOVA di un'applicazione nota prende il nome "Rusty" seguito dalla funzione in inglese, in una sola parola: RustyFiles.
- "E così via" è interpretato come esteso a tutte le applicazioni native del cap. 19.
- Il prefisso NOVA resta alla piattaforma: kernel, servizi, framework, Shell con Launcher, Dock e Control Center, Installer, Recovery, Update, temi.
- Nome e marchio sono distinti: le applicazioni Rusty restano componenti ufficiali NOVA, con identità, firma e provenienza verificabili (REV5, cap. 3).

| Nome precedente | Nuovo nome | Riferimenti |
|---|---|---|
| NOVA Files, NOVA File Manager | RustyFiles | Cap. 19; REV8, cap. 5 |
| NOVA Store | RustyStore | Cap. 14 e 19; REV10, cap. 5 |
| NOVA Settings | RustySettings | Cap. 19 |
| NOVA System Monitor | RustyMonitor | Cap. 19 |
| NOVA Security Center | RustySecurity | Cap. 19 |
| NOVA Audio | RustyAudio | Cap. 19 |
| NOVA Display | RustyDisplay | Cap. 19 |
| NOVA Power | RustyPower | Cap. 19 |
| NOVA Accessibility | RustyAccessibility | Cap. 19 |
| NOVA Accounts | RustyAccounts | Cap. 19 |
| NOVA Terminal | RustyTerminal | Cap. 19 |
| NOVA Browser | RustyBrowser | Cap. 2, 19 e 22 |
| NOVA Vault | RustyVault | Cap. 2, 19 e 23 |

Solo RustyFiles è un nome indicato dal responsabile del progetto. Gli altri sono ricavati dalla regola.

NOVA Files e NOVA File Manager indicavano la stessa applicazione: da questa revisione il nome è uno solo.

Per il Vault cambia il nome dell'applicazione. I servizi di sistema che custodiscono chiavi e credenziali, come NOVA Crypto Service, mantengono il proprio.

## 4. Decisioni precedenti sostituite

Come richiede la REV4, cap. 35, il testo storico non viene modificato. Dove le revisioni precedenti usano un nome della prima colonna per l'applicazione, si legge il nuovo nome. In particolare:

- cap. 22, "Nome approvato: NOVA Browser": sostituito da RustyBrowser;
- righe "Browser" e "Vault" del registro nel cap. 2: cambia il nome, non il contenuto della decisione;
- REV13, cap. 3, sui linguaggi diversi da Rust: per i programmi del progetto vale il cap. 2 di questa revisione; per driver, firmware, utility di sviluppo e dipendenze resta com'è.

Funzioni, permessi, sandbox, privacy e fasi di sviluppo non cambiano.

## 5. Omonimie rilevate

Ricerca svolta il 26 dicembre 2026 su GitHub e crates.io, per nome esatto o quasi. Non è una ricerca di anteriorità sui marchi.

| Nome | Progetti esistenti | Vicinanza |
|---|---|---|
| RustyFiles | [`gelenmedya/rustyfiles`](https://github.com/gelenmedya/rustyfiles), circa 22.000 stelle, MIT, sito `rustyfiles.com`: gestore file in Rust per Windows, macOS e Linux | **Alta:** stesso nome e stessa funzione |
| RustyVault | [`Tongsuo-Project/RustyVault`](https://github.com/Tongsuo-Project/RustyVault), circa 400 stelle, Apache-2.0: gestione di segreti; un gestore di password su crates.io | **Alta:** funzione affine |
| RustyStore | `rusty-store` su crates.io: libreria di salvataggio dati | Bassa |
| RustyAudio | `rusty_audio` su crates.io: libreria sonora | Bassa |
| RustySecurity | `rusty-security` su crates.io: utilità per server Linux | Media |
| RustyTerminal | RustyTerm, terminale con nome simile | Media |
| RustyBrowser, RustySettings, RustyMonitor | Solo progetti con una stella o nessuna | Bassa |
| RustyDisplay, RustyPower, RustyAccessibility, RustyAccounts | Nessuno trovato | Nessuna |

I nomi si usano nella progettazione. Prima di una distribuzione pubblica vanno verificati insieme al marchio NOVA (REV11, cap. 8; REV14, cap. 2), compresa la politica sul marchio Rust. Nessun codice, disegno o testo dei progetti omonimi viene ripreso senza la verifica di licenza già prevista.

## 6. Questioni aperte

| ID | Questione | Proposta |
|---|---|---|
| R-01 | Il motore di RustyBrowser: il cap. 22 chiede un motore esistente. Chromium è in gran parte in C++; Servo è in Rust, ma usa SpiderMonkey, in C++, per JavaScript | Interfaccia e integrazione in Rust, motore trattato come dipendenza esterna isolata. Servo preferito, Chromium solo con approvazione esplicita. La scelta del motore resta alla Fase 16 |
| R-02 | Librerie non Rust usate dalle applicazioni, per esempio SQLite o i codec | Preferire alternative in Rust mature; ammettere le altre con un ADR che ne spieghi il motivo |
| R-03 | Nome definitivo delle applicazioni con omonimia alta: RustyFiles e RustyVault | Decidere prima della distribuzione pubblica, meglio prima di pubblicare pacchetti o icone con quel nome |
| R-04 | Strumenti con interfaccia non elencati nel cap. 19: NOVA IDE, System Diagnostics, Backup & Restore, Assistant | Nome attuale fino a una scelta esplicita. Se realizzati dal progetto, sono comunque in Rust; per l'IDE resta possibile integrare strumenti esterni (REV10, cap. 3) |
| R-05 | Applicazioni presenti nei mockup ma non nel cap. 19: editor di testo, foto, musica, video | Applicare la stessa regola quando saranno approvate |
| R-06 | Nomi dei crate, come `nova-files` nel cap. 24 | Fissarli alla creazione di ciascun crate, verificando le collisioni (DO, cap. 4) |

Le proposte non sono decisioni approvate.

## 7. Criteri di verifica

1. Ogni applicazione del progetto ha il codice sorgente in Rust; le eccezioni ammesse sono registrate con un ADR.
2. Le dipendenze in altri linguaggi compaiono nell'inventario previsto dalla REV11.
3. Interfaccia, documentazione e pacchetti usano per ogni applicazione un solo nome.
4. Le applicazioni di terze parti e quelle Linux restano distinguibili da quelle ufficiali e non si presentano come applicazioni NOVA.

## 8. Registro revisioni

- REV15: programmi del progetto scritti in Rust; applicazioni native con nomi della famiglia Rusty, a partire da RustyFiles; unificati NOVA Files e NOVA File Manager; registrate omonimie e questioni R-01–R-06. REV14 e tutto il contenuto precedente sono conservati integralmente.
- Nessuna di queste decisioni implica che un'applicazione sia già implementata: lo sviluppo segue le fasi della roadmap.



---

# REV16 — Libreria standard di Rust e compatibilità Linux nella roadmap

**Stato:** proposta del 26 dicembre 2026; diventa approvata con l'unione della relativa pull request. Specifica progettuale, non implementazione.  
**Regola di continuità:** questa revisione conserva integralmente la REV15 e aggiunge le decisioni successive. Il file della REV15 rimane invariato.

## 1. Obiettivo

Assegnare una fase a due requisiti che le Fasi 0-19 del DO, cap. 6, non collocano:

- il supporto della libreria standard di Rust (`std`), che la specifica non cita;
- il Linux Compatibility Layer (cap. 15), presente solo nella Milestone 11.

Senza `std` le applicazioni Rusty e quelle di terze parti in Rust non possono usare file, thread e rete nel modo consueto. Senza il secondo non funziona alcun programma Linux. La lacuna è emersa preparando il catalogo delle applicazioni candidate per RustyStore.

## 2. In sintesi

| Requisito | Collocazione | Risultato atteso |
|---|---|---|
| `std`, prima versione utilizzabile | **Fase 8** | Un programma Rust ordinario legge file, crea thread e scrive testo |
| `std`, rete | Fase 10 | Connessioni TCP e UDP e risoluzione dei nomi |
| `std`, versione per sviluppatori esterni | Fase 14 | Target e libreria inclusi nello SDK, con versione dichiarata |
| Compatibilità Linux | **Nuova Fase 14B**, tra la 14 e la 15 | Programmi Linux da riga di comando, provati e isolati |

La numerazione esistente non cambia. Il suffisso segue l'uso già fatto per la Milestone 10B ed evita di spostare i riferimenti alle Fasi 15-19.

## 3. Libreria standard di Rust

### 3.1 Alternative

| Collocazione | Vantaggi | Svantaggi |
|---|---|---|
| Fase 6, con l'IPC | Disponibile subito per i servizi | Mancano i file; le interfacce del kernel sono ancora instabili e la libreria andrebbe rifatta più volte |
| **Fase 8, con il VFS** | Processi, thread, IPC e file esistono già; servizi e applicazioni dalla Fase 9 in poi nascono su una base comune | La Fase 8 diventa più ampia; i servizi delle Fasi 6-7 restano `no_std` |
| Fase 14, con lo SDK | Interfacce più mature | Servizi, rete, audio e desktop sarebbero scritti senza `std` e poi adattati |

**Scelta proposta: Fase 8**, come ultima attività della fase, dopo VFS e permessi.

### 3.2 Attività per fase

- **Fasi 5-7:** programmi user-space in Rust `no_std`, con `alloc` quando esiste un allocatore. Una piccola libreria NOVA racchiude le chiamate al kernel, così che nessun programma dipenda direttamente dai loro numeri.
- **Fase 8:**
  1. definire il target `x86_64` di NOVA OS per i programmi user-space, distinto da quello del kernel;
  2. realizzare il livello di piattaforma di `std` per memoria, thread, sincronizzazione, tempo, file, argomenti, variabili d'ambiente, processi e ingresso/uscita standard;
  3. restituire un errore "non supportato" per ciò che manca, senza simularlo;
  4. eseguire i test e un primo programma di terze parti.
- **Fase 10:** aggiungere rete e risoluzione dei nomi.
- **Fase 14:** distribuire target e libreria con lo SDK, con regole di compatibilità e deprecazione (REV10, cap. 4).

### 3.3 Vincoli

- `std` non concede privilegi. Ogni operazione passa da capability e policy: senza permesso si ottiene un errore, non un accesso.
- Il kernel resta `no_std`.
- Un target nuovo richiede di compilare `std` dai sorgenti e di modificarla. La regola del DO sull'uso di Rust stabile resta valida: funzioni nightly o modifiche alla toolchain vanno limitate, documentate e motivate con un ADR.
- Le modifiche a `std` sono codice di terze parti modificato e si registrano nell'inventario delle licenze.

### 3.4 Criteri di accettazione aggiuntivi

Per la Fase 8:

1. un programma di prova usa file, thread e processi in QEMU con sola `std`;
2. gli accessi non autorizzati falliscono con un errore verificato dai test;
3. le funzioni mancanti sono elencate in una tabella pubblica;
4. un programma di terze parti da riga di comando funziona, con versione, licenza e modifiche registrate. Il primo candidato è `hexyl`; se richiede librerie non ancora disponibili, il limite va documentato e si sceglie un altro programma.

Per la Fase 10, un programma di prova apre connessioni solo se ha il permesso di rete.

## 4. Compatibilità Linux

### 4.1 Alternative

| Collocazione | Vantaggi | Svantaggi |
|---|---|---|
| Dopo la Fase 8 o 9 | Molti programmi disponibili presto | Mancano rete, pacchetti e desktop; sottrae lavoro alle basi native e può condizionarne le interfacce |
| **Fase 14B, dopo pacchetti e aggiornamenti** | Sandbox, rete e gestione dei pacchetti esistono già; rispetta l'ordine delle Milestone, con la 11 dopo desktop e pacchetti e prima di browser e Vault | I programmi Linux arrivano tardi |
| Dopo la Fase 19 | Nessun carico prima del rilascio | Contraddice l'ordine delle Milestone per una funzione già decisa |

**Scelta proposta: Fase 14B.**

### 4.2 Fase 14B — Linux Compatibility Layer

Prerequisiti: Fasi 5-10 e 14 concluse. Le applicazioni grafiche richiedono anche le Fasi 12-13, l'audio la Fase 11.

Procedere nell'ordine del cap. 15, un livello alla volta:

1. scelta dell'ABI iniziale e delle chiamate di sistema da supportare, con ADR;
2. caricamento di eseguibili ELF statici e programmi da riga di comando;
3. librerie dinamiche, runtime comuni e rete;
4. applicazioni grafiche;
5. audio, periferiche e casi complessi.

La Fase 14B si conclude con i livelli 1-3. I livelli 4 e 5 sono incrementi successivi, ciascuno con piano e approvazione propri, e non bloccano la Fase 15.

### 4.3 Vincoli

- I processi Linux restano isolati, senza accesso diretto al kernel NOVA né privilegi ereditati (cap. 6.6).
- Le interfacce native non si modellano su quelle di Linux. Nelle Fasi 5-8 si evita soltanto di rendere impossibile un'aggiunta successiva.
- Pacchetti e applicazioni Linux restano distinti da quelli nativi, anche in RustyStore.
- L'eventuale riuso di componenti esistenti richiede verifica di licenza e provenienza.

### 4.4 Criteri di accettazione

1. Suite di test riproducibile in QEMU, con test negativi sull'isolamento.
2. Una chiamata di sistema non supportata produce un errore definito e registrato localmente.
3. Matrice pubblica delle applicazioni provate, con versione ed esito.
4. Il sistema funziona anche con il livello disattivato o non installato.

## 5. Effetti su RustyStore e applicazioni

- Il porting nativo in Rust è la via preferita per i programmi che lo consentono. La compatibilità Linux serve agli altri.
- La Fase 8 permette le prime prove di programmi di terze parti. La distribuzione tramite RustyStore resta alla Fase 14.
- Le applicazioni Rusty usano `std` e il toolkit NOVA e non dipendono dal livello Linux.

## 6. Questioni aperte

| ID | Questione | Proposta | Quando serve |
|---|---|---|---|
| S-01 | Dove mantenere il supporto a `std`: copia modificata del progetto o proposta a Rust come target Tier 3 | Copia circoscritta e legata alla versione della toolchain; valutare la proposta a Rust quando le interfacce saranno stabili | Fase 8 |
| S-02 | Molti crate usano `libc`, e alcuni compilano codice C | Valutare un sottoinsieme di libreria C in Rust, per esempio studiando relibc di Redox OS, dopo la verifica di licenza | Fase 8, o prima dei porting che la richiedono |
| S-03 | Prima ABI Linux, chiamate di sistema e collocazione della traduzione tra kernel e user-space | Nessuna scelta ora: serve un ADR con prove | Fase 14B |

Le proposte non sono decisioni approvate. C-05 e C-06 del registro delle decisioni restano aperte.

## 7. Rapporto con le revisioni precedenti

- DO, cap. 6: le Fasi 8, 10 e 14 ricevono le attività del cap. 3 di questa revisione; tra la 14 e la 15 si aggiunge la Fase 14B.
- Milestone 11: resta come riferimento per attività e criteri, secondo la decisione che adotta le Fasi 0-19.
- Le attività già previste per ciascuna fase non cambiano. La Fase 2 in corso non è toccata.

## 8. Registro revisioni

- REV16: supporto di `std` assegnato alla Fase 8, con rete nella Fase 10 e SDK nella Fase 14; Linux Compatibility Layer assegnato alla nuova Fase 14B; registrate le questioni S-01–S-03. REV15 e tutto il contenuto precedente sono conservati integralmente.
- Nessuna di queste decisioni implica che un componente sia già implementato: l'avvio di ogni fase richiede le approvazioni previste.


---

# REV17 — NOVA Interaction Engine

**Stato:** requisiti indicati dal responsabile del progetto il 26 dicembre 2026; architettura e collocazione sono proposte e diventano approvate con l'unione della relativa pull request. Specifica progettuale, non implementazione.  
**Regola di continuità:** questa revisione conserva integralmente la REV16 e aggiunge le decisioni successive. Il file della REV16 rimane invariato.

## 1. Obiettivo

NOVA OS offre un sistema di interazione altamente personalizzabile, chiamato ufficialmente **NOVA Interaction Engine**. Ogni utente può configurare mouse, tastiera, touchpad, touchscreen, finestre, desktop, menu, pannelli e componenti dell'interfaccia, e costruirsi un'esperienza coerente con le proprie preferenze.

macOS è un punto di partenza per i comportamenti, non un modello da copiare: valgono i vincoli di originalità della REV8, cap. 1.

## 2. Componenti

| Nome | Ruolo | Privilegi |
|---|---|---|
| **NOVA Interaction Engine** | Insieme dei componenti qui elencati | Nessuno proprio |
| **NOVA Gesture Manager** | Servizio che riconosce i gesti, risolve i conflitti e applica i profili | Riceve gli eventi dall'Input Manager; nessun accesso ai dispositivi |
| **NOVA Edit Mode** | Modalità di modifica dell'interfaccia, nella Desktop Shell | Solo componenti che la espongono |
| **NOVA Interaction Settings** | Sezione "Interazione e gesti" di RustySettings | Modifica le preferenze dell'utente corrente |

L'Input Manager (cap. 17.1) resta responsabile dei dispositivi e consegna eventi uniformi. Il Gesture Manager si integra con Desktop Shell, Window Manager, Input Manager e Accessibility Service tramite interfacce versionate. Non richiede privilegi del kernel. Si può aggiornare e riavviare senza compromettere kernel, finestre e applicazioni: se si arresta, clic e tastiera continuano a funzionare con il comportamento Standard.

## 3. Interazioni supportate

- clic singolo, doppio, destro, centrale e prolungato;
- pressione multipla e trascinamento;
- swipe, pinch, rotazione e gesti multitouch;
- scorciatoie da tastiera e combinazioni di mouse e tastiera.

Le azioni si configurano globalmente e, quando supportato, per applicazione e per contesto. Le soglie di tempo e di movimento sono configurabili.

Il Gesture Manager è responsabile di rilevamento, durate, combinazioni, configurazione delle azioni, conflitti, profili, dispositivi e integrazione con l'accessibilità.

## 4. Comportamento iniziale

Sono valori di partenza del profilo Standard, che l'utente può cambiare. Non sono comportamenti obbligatori.

| Interazione | Azione iniziale |
|---|---|
| Clic singolo | Seleziona; in alternativa apre, a scelta dell'utente |
| Doppio clic | Apre file, cartelle e applicazioni |
| Clic destro | Menu contestuale personalizzabile |
| Clic centrale | Azione configurabile |
| Pressione di 0,5 secondi | Anteprima |
| Pressione di 1 secondo | Menu contestuale |
| Pressione di 3 secondi | Selezione o Edit Mode, secondo il componente |
| Pressione di 10 secondi | Nessuna azione, finché l'utente non ne assegna una |
| Swipe con due dita | Scorrimento |
| Swipe con tre dita | Cambio di desktop virtuale |
| Swipe con quattro dita | Panoramica delle finestre |
| Pinch | Zoom o panoramica, secondo il contesto |

## 5. NOVA Edit Mode

Una pressione di tre secondi su un componente della Desktop Shell apre la modalità di modifica:

1. il componente viene evidenziato;
2. compaiono i punti di ridimensionamento;
3. il componente si trascina in un'altra posizione;
4. se ne modificano dimensione e forma;
5. se ne scelgono trasparenza, colore, disposizione, visibilità e comportamento;
6. il layout si salva.

Vale per Dock, pannelli, widget, Controlli Rapidi, launcher e componenti nativi della Desktop Shell. Ogni modifica mostra un'anteprima, si può annullare e si applica solo con una conferma. Edit Mode si apre anche dal menu contestuale, dalle Impostazioni e da tastiera.

Le applicazioni possono esporre propri componenti attraverso API e permessi specifici. Senza API e autorizzazione esplicita nessun componente di un'altra applicazione è modificabile.

## 6. NOVA Interaction Settings

Percorso: **Impostazioni, Interazione e gesti**.

| Categoria | Personalizzazione |
|---|---|
| Mouse | Clic, doppio clic, tasti, rotella |
| Touchpad | Swipe, pinch, pressione |
| Touchscreen | Tocchi, trascinamenti, gesti |
| Tastiera | Scorciatoie globali e combinazioni |
| Gesti | Azioni assegnate, globali e per applicazione |
| Pressioni prolungate | Durata e azione |
| Finestre | Apertura, chiusura, spostamento |
| Desktop | Dock, widget, pannelli, aree di lavoro |
| Animazioni | Velocità e comportamento |
| Accessibilità | Sensibilità, durate, alternative |

Ogni configurazione si può modificare, provare, salvare e ripristinare ai valori originali.

## 7. Profili

Profili iniziali: **Standard**, **macOS-like**, **Touch**, **Minimal**, **Personalizzato**. L'utente può crearne altri, rinominarli, duplicarli, esportarli, importarli e cancellarli. I profili iniziali si duplicano ma non si modificano, così il ripristino è sempre possibile.

Un profilo contiene solo dati: associazioni tra interazioni e azioni di un elenco noto. Non contiene comandi, programmi o script. Un file importato si controlla per intero prima dell'uso e si mostra all'utente con le differenze; se contiene voci non valide viene rifiutato.

## 8. Conflitti e sicurezza

- Un gesto produce una sola azione. La priorità è definita e verificabile, e le Impostazioni segnalano i conflitti prima del salvataggio.
- Una pressione prolungata mostra il grado raggiunto. L'azione parte al rilascio; spostare il puntatore o premere Esc la annulla. Così un grado più lungo non attiva quelli precedenti.
- Le azioni sensibili mostrano un'anteprima o chiedono conferma.
- Le operazioni distruttive non si possono associare a gesti facili da attivare per errore. Eliminare definitivamente dati richiede sempre una conferma, qualunque sia il gesto.
- Un gesto non concede permessi: l'azione segue le stesse regole del Permission Engine di un clic o di un comando.
- Un'applicazione riceve solo i gesti destinati alle proprie finestre. Per averne di globali serve un permesso.
- Alcune interazioni restano riservate al sistema e non si riassegnano: sblocco e richieste di password, uscita da una modalità, ripristino del profilo Standard.
- La cronologia dei gesti e dei tasti non viene registrata.

## 9. Accessibilità

- sensibilità e durate regolabili;
- disattivazione dei gesti complessi;
- alternativa da tastiera e con un puntatore semplice per ogni funzione, Edit Mode compreso;
- compatibilità con lo screen reader;
- modalità per difficoltà motorie;
- riduzione delle animazioni.

Le regole di accessibilità prevalgono sul profilo attivo.

## 10. Collocazione nella roadmap

| Fase | Attività aggiunte |
|---|---|
| **Fase 12** | Driver in user-space per tastiera, mouse, puntatore assoluto e multitouch virtuali di QEMU; primo Input Manager, necessario a Graphics Server e Window Manager |
| **Fase 13** | Gesture Manager, profili salvati per utente, Interaction Settings, Edit Mode, alternative accessibili |
| **Fasi successive, secondo l'hardware** | Touchpad e touchscreen fisici, provati per modello |

Le Fasi 0-19 citano l'Input Manager nella Fase 13 ma non assegnano i driver di tastiera e mouse ad alcuna fase: questa revisione colma la lacuna. Le parti indipendenti dal sistema, cioè il riconoscimento dei gesti e le regole dei profili, possono essere sviluppate e provate prima, come già avviene per temi e componenti.

QEMU non offre un touchpad: i gesti di touchpad si provano con sequenze registrate finché non è disponibile un dispositivo reale, e fino ad allora non si dichiarano supportati.

## 11. Criteri di completamento

1. Le configurazioni vengono salvate e persistono dopo il riavvio.
2. I gesti funzionano sui dispositivi dichiarati supportati.
3. I conflitti sono gestiti e coperti da test.
4. I profili funzionano, compresi esportazione, importazione e ripristino.
5. Le azioni personalizzate si possono provare prima di salvarle.
6. L'accessibilità è verificata: ogni funzione si raggiunge da tastiera e con lo screen reader.
7. Le prestazioni non vengono compromesse, secondo limiti misurati e dichiarati.
8. L'arresto del Gesture Manager non blocca puntatore, tastiera o applicazioni.

## 12. Questioni aperte

| ID | Questione | Proposta | Quando serve |
|---|---|---|---|
| I-01 | "macOS" è un marchio di Apple: il nome "macOS-like" può creare problemi in un prodotto distribuito | Usarlo nella progettazione; scegliere un nome originale, per esempio "Fluido", prima della distribuzione pubblica | Prima di una distribuzione |
| I-02 | La rotazione e i gesti con tre o più dita sul touchscreen possono sovrapporsi a quelli delle applicazioni | Tre o più dita al sistema, una e due all'applicazione | Fase 13 |
| I-03 | Libertà di forma in Edit Mode | Forme e raggi compatibili con il Design System, non contorni arbitrari | Fase 13 |

Le proposte non sono decisioni approvate.

## 13. Rapporto con le revisioni precedenti

- Cap. 17.1 e 27.2: l'Input Manager conserva il proprio ruolo; il Gesture Manager gli si affianca.
- REV8, cap. 2 e 7: Edit Mode è il modo in cui si personalizza la disposizione del desktop, già approvata.
- DO, cap. 6: le Fasi 12 e 13 ricevono le attività del cap. 10 di questa revisione.
- Restano validi i vincoli su iniezione di eventi e keylogging (cap. 27.2).

## 14. Registro revisioni

- REV17: NOVA Interaction Engine con Gesture Manager, Edit Mode, Interaction Settings e profili; driver di input assegnati alla Fase 12; registrate le questioni I-01–I-03. REV16 e tutto il contenuto precedente sono conservati integralmente.
- Nessuna di queste decisioni implica che un componente sia già implementato: l'avvio di ogni fase richiede le approvazioni previste.


---

# REV18 — Suoni di sistema e NOVA Sound Manager

**Stato:** requisiti indicati dal responsabile del progetto il 26 dicembre 2026, che ha approvato anche il piano per tappe. Specifica progettuale, non implementazione.  
**Regola di continuità:** questa revisione conserva integralmente la REV17 e aggiunge le decisioni successive. Il file della REV17 rimane invariato.

## 1. Obiettivo

NOVA OS ha un insieme ufficiale di 40 suoni di sistema, creati per il progetto, e un servizio che li riproduce secondo le preferenze dell'utente: **NOVA Sound Manager**.

Un suono accompagna un evento, non lo sostituisce: ogni evento importante si comunica anche con testo o immagini.

## 2. File — approvati

- I suoni sono in `assets/audio/` e non si ricreano, non si ricodificano e non si normalizzano.
- Il catalogo ricevuto con i suoni resta invariato in `docs/audio/suoni/`. `assets/audio/catalogo.txt` assegna a ogni evento un identificatore stabile, un file e i profili che lo attivano.
- Un controllo automatico segnala file mancanti, alterati o fuori catalogo.

## 3. NOVA Sound Manager

| Aspetto | Requisito |
|---|---|
| Collocazione | Servizio in user-space, in Rust, senza privilegi; usa il servizio audio (cap. 27.1) come gli altri programmi |
| Percorso | Evento, catalogo, preferenze, servizio audio |
| Interfaccia | Versionata; chi segnala un evento non attende il suono |
| Assenza dell'audio | Silenzio. Avvio, accesso, aggiornamenti e chiusura proseguono |
| File mancante o alterato | Tace solo quel suono, e il motivo va nel registro |
| Raffiche | Ripetizioni ravvicinate ignorate, code limitate, pochi suoni insieme |
| Applicazioni | Possono chiedere solo suoni generici di notifica. Non possono sostituire i suoni di sistema, imitarne gli avvisi o aggirare le preferenze |
| Riservatezza | Nessun accesso a microfono o rete, nessuna telemetria |

## 4. Impostazioni

- volume dei suoni di sistema, separato da quello delle applicazioni;
- silenzio globale e scelta per singolo evento;
- anteprima di ogni suono;
- ripristino dei valori iniziali;
- suoni sostitutivi scelti dall'utente, solo da file controllati e con limiti di formato e durata;
- rispetto di Non disturbare, sessione bloccata e profili energetici, quando esistono.

Le preferenze valgono per utente. Prima dell'accesso valgono quelle del computer.

## 5. Profili

| Profilo | Suoni attivi |
|---|---|
| **Silenzioso** | Nessuno |
| **Minimal** | 6: errore di sistema, avviso importante, batteria scarica, batteria critica, aggiornamento fallito, backup fallito |
| **Standard**, predefinito | I 17 attivi nel catalogo originale |
| **Completo** | Tutti i 40, compresi quelli dell'interfaccia |
| **Personalizzato** | Nasce dal profilo in uso quando si cambia un singolo evento |

I suoni dell'interfaccia sono disattivati per impostazione predefinita.

## 6. Tappe

| Tappa | Contenuto | Prerequisiti |
|---|---|---|
| **S1** | File, catalogo e controlli | Nessuno |
| **S2** | Regole: profili, preferenze, lettura dei file, limiti alle ripetizioni | S1 |
| **S3** | Servizio e interfaccia per i programmi | S2, Fase 11 |
| **S4** | Preferenze salvate, anteprima, suoni sostitutivi, limiti per le applicazioni | S3 |
| **S5** | Eventi già presenti nel sistema | S4 |
| **S6** | Pagina Suoni in RustySettings | Fase 13 |

Gli altri eventi si collegano nella fase che realizza la funzione da cui nascono: desktop nelle Fasi 12 e 13, aggiornamenti nella 14, backup nella 15. Batteria, alimentatore, sospensione, Bluetooth e USB seguono i rispettivi componenti.

## 7. Criteri di completamento

1. Ogni evento del catalogo ha un file presente, integro e nel formato previsto.
2. File mancanti, alterati o non supportati non interrompono il servizio.
3. Silenzio globale, scelte per evento, volume, profili, anteprima e ripristino sono coperti da test.
4. Le preferenze restano dopo il riavvio e sono separate per utente.
5. Il sistema funziona senza scheda audio, e se la scheda viene tolta durante un suono.
6. Ripetizioni e raffiche rispettano i limiti dichiarati.
7. Un'applicazione non può produrre un suono riservato al sistema.

Un evento si dichiara collegato solo dopo una prova che parte dalla funzione reale.

## 8. Rapporto con le revisioni precedenti

- Cap. 27.1 e Fase 11: il servizio audio conserva il proprio ruolo; il Sound Manager è uno dei suoi client.
- REV8, cap. 6: vale anche per i suoni la regola per cui le applicazioni non possono falsificare notifiche di sistema.
- REV15: NOVA Sound Manager è un servizio della piattaforma e mantiene il prefisso NOVA.

## 9. Registro revisioni

- REV18: 40 suoni di sistema, NOVA Sound Manager, profili, impostazioni e tappe S1-S6. REV17 e tutto il contenuto precedente sono conservati integralmente.
- Nessuna di queste decisioni implica che un componente sia già implementato: l'avvio di ogni fase richiede le approvazioni previste.


---

# REV19 — Edizioni, prestazioni adattive e completamento dell'Interaction Engine

**Stato:** contiene decisioni approvate dal responsabile del progetto e proposte tecniche di Claude Code, distinte nel cap. 2. L'unione della pull request aggiunge il documento al repository: non approva le proposte né le questioni E-01–E-06, e non avvia alcuna tappa. Specifica progettuale, non implementazione.  
**Regola di continuità:** questa revisione conserva integralmente la REV18 e aggiunge le decisioni successive. Il file della REV18 rimane invariato.

## 1. Origine

Il responsabile del progetto ha consegnato un documento che parte dalla REV13 e aggiunge due capitoli, numerati REV14 e REV15. Quei numeri nel progetto appartengono già ad altre decisioni, quindi il contenuto entra qui:

| Capitolo ricevuto | Collocazione |
|---|---|
| "REV14", NOVA Interaction Engine | Cap. 3: solo ciò che la REV17 non conteneva |
| "REV15", edizioni, prestazioni e adattamento | Allegato A, per intero |

Il documento ricevuto non contiene le REV14-REV18 del progetto perché nasce prima di esse: non le annulla.

## 2. Che cosa è approvato e che cosa è proposto

Ogni capitolo riporta il proprio stato:

- **Approvato:** deciso dal responsabile del progetto nel documento consegnato.
- **Requisito ricevuto:** contenuto nel documento consegnato; i dettagli di realizzazione vanno verificati durante lo sviluppo.
- **Proposta di Claude Code:** da approvare in modo esplicito. Il merge non basta.

### 2.1 Decisioni approvate dal responsabile del progetto

1. Tre edizioni: NOVA OS Light, con desktop grafico minimale, NOVA OS Pro e NOVA OS AI Integrated.
2. Pro adatta grafica e prestazioni all'hardware; l'utente può controllare e bloccare le preferenze.
3. AI Integrated usa soprattutto AI locale; il sistema essenziale non dipende dal cloud.
4. NOVA Adaptive Performance Engine applica da solo ottimizzazioni consentite, reversibili e verificabili.
5. Se la RAM scarseggia, la risposta è progressiva e può arrivare a sospendere le applicazioni inattive, conservandone lo stato quando possibile.
6. Gli obiettivi di RAM sono ambiziosi e da misurare, non risultati.
7. Distribuzione e installazione sono modulari.
8. L'idoneità dell'hardware per AI Integrated si valuta automaticamente.
9. La personalizzazione delle interazioni è massima, globale e per singola applicazione, dalle Impostazioni e da strumenti visuali, nel rispetto di sicurezza, stabilità, accessibilità e prestazioni. Le applicazioni di terze parti espongono i propri punti di personalizzazione tramite API autorizzate.

La decisione 1 sostituisce l'edizione unica iniziale della REV7, cap. 2. Le altre decisioni precedenti restano valide.

### 2.2 Proposte tecniche di Claude Code, non approvate

| ID | Proposta | Dove |
|---|---|---|
| T-01 | Ordine di priorità completo tra regole, profili assegnati e regole temporanee | Cap. 3.8 |
| T-02 | Modo in cui i profili iniziali diventano modificabili | Cap. 3.8 |
| T-03 | Unione dei moduli equivalenti e significato di "NOVA Memory Manager" | Cap. 4.2 |
| T-04 | Interventi sui componenti esistenti | Cap. 5 |
| T-05 | Tappe P1-P9, loro ordine e fase | Cap. 6 |
| T-06 | Suoni di riscontro tramite NOVA Sound Manager e momento in cui scrivere i documenti | Cap. 3.8 |
| E-01–E-06 | Questioni aperte, con una soluzione suggerita | Cap. 7 |

## 3. Interaction Engine: aggiunte alla REV17

**Stato:** requisiti ricevuti, tranne il cap. 3.8, che contiene proposte di Claude Code.

La massima personalizzazione, globale e per singola applicazione, è un requisito ufficiale. La REV17 ne copriva già la maggior parte: clic, pressioni, gesti, priorità, Edit Mode, profili di soli dati, sicurezza e accessibilità. Si aggiunge quanto segue.

### 3.1 Regole

- Un'applicazione può avere sensibilità, velocità e soglie proprie, oltre alle azioni.
- Un profilo si può assegnare a un'applicazione o a un contesto, se supportato.
- I profili iniziali sono configurazioni modificabili e ripristinabili. La REV17, cap. 7, permetteva solo di duplicarli.
- Una regola si può duplicare e disattivare senza cancellarla.
- L'utente vede quale regola è attiva in un punto, da dove proviene, e può tornare a quella globale.
- Le regole di un'applicazione prevalgono su quelle globali solo nel contesto dichiarato. I vincoli di sicurezza e accessibilità prevalgono sempre.
- La regola di un'applicazione si lega alla sua identità verificata, non al nome mostrato.

### 3.2 Dispositivi e gesti

- Penne, gesti del mouse, trascinamento con più dita e sequenze miste di tasti e puntatore, quando il dispositivo li supporta.
- Riscontro visivo, sonoro o aptico, configurabile.
- Protezione dagli input ripetuti involontari.
- Le funzioni che il dispositivo non supporta sono indicate come tali.

### 3.3 Edit Mode

- Si regolano anche allineamento, margini e spaziature, entro limiti definiti.
- La pressione di tre secondi che apre Edit Mode si può modificare o disattivare.
- Ogni componente modificabile dichiara: identificatore, modifiche e proprietà ammesse, limiti di dimensione e posizione, dipendenze, ripristino e permessi richiesti.

### 3.4 Interaction Settings

Si aggiungono le categorie **Penna e dispositivi compatibili** e **Feedback**, un'area di prova per ogni modifica e l'elenco dei conflitti.

### 3.5 Applicazioni

Interfacce pubbliche e versionate permettono alle applicazioni di dichiarare contesti, azioni, gesti e componenti modificabili, di ricevere gli eventi autorizzati e di mostrare anteprime. Le applicazioni Linux restano nei limiti dell'ambiente di compatibilità: non si promette la personalizzazione del loro interno.

### 3.6 Configurazioni, verifiche e documenti

Il formato ha una versione e una migrazione. Una configurazione non valida non impedisce l'avvio della Desktop Shell né blocca i dispositivi: si torna al profilo Standard e si annota il motivo nel registro locale. Il ripristino deve riuscire anche quando il puntatore non è utilizzabile.

Le verifiche comprendono anche carico e latenza dell'input, isolamento tra applicazioni, dispositivi con capacità diverse e migrazione delle configurazioni.

Documenti richiesti, in `docs/design/`: `NOVA_INTERACTION_ENGINE.md`, già presente, `NOVA_GESTURE_MANAGER.md`, `NOVA_EDIT_MODE.md`, `NOVA_INTERACTION_SETTINGS.md`, `NOVA_INTERACTION_API.md` e `NOVA_INTERACTION_TEST_PLAN.md`.

### 3.7 Punti in cui prevale la REV17

- **Azioni distruttive:** il testo ricevuto le esclude solo come valore predefinito delle pressioni prolungate. Resta il divieto della REV17, cap. 8, più prudente.
- **Pressione di 10 secondi:** nessuna azione finché l'utente non la assegna, in entrambi i testi.

### 3.8 Proposte di Claude Code

- **T-01, priorità:** vincoli di sicurezza e accessibilità; regola dell'applicazione; profilo assegnato all'applicazione; regola globale del profilo attivo; comportamento predefinito NOVA. Le regole temporanee valgono solo durante la modalità che le ha create.
- **T-02, profili iniziali:** l'utente modifica una copia con lo stesso nome; il sistema conserva l'originale per il ripristino.
- **T-06, suoni e documenti:** i suoni di riscontro passano da NOVA Sound Manager (REV18); ogni documento mancante si scrive con la tappa che realizza il rispettivo componente.

## 4. Edizioni e prestazioni: come leggere l'Allegato A

### 4.1 Testo ricevuto

**Stato:** decisioni approvate e requisiti ricevuti. Nell'Allegato A le decisioni approvate sono nei cap. 1 e 15; valori numerici, moduli e soglie restano obiettivi o candidati, come il testo stesso indica.

L'Allegato A riporta il capitolo ricevuto. Sono stati adeguati solo i nomi delle applicazioni, secondo la REV15, e i rimandi al numero di revisione:

| Testo ricevuto | Allegato A |
|---|---|
| File Manager essenziale | RustyFiles essenziale |
| NOVA Vault | RustyVault |
| NOVA Browser | RustyBrowser |
| NOVA Store | RustyStore |
| REV14 e REV15 come numero del documento | REV18 e REV19 |

### 4.2 Raccordo con la REV4 (T-03)

**Stato:** proposta di Claude Code.

Il Performance Engine della REV4, cap. 41, e NOVA Adaptive Performance Engine sono lo stesso componente. I moduli dell'Allegato A, cap. 13, si sommano a quelli della REV4, cap. 41.7, senza duplicarli:

| Allegato A | REV4 | Regola |
|---|---|---|
| `nova-performance-controller` | `nova-performance-engine`, `nova-performance-policy` | Un solo componente |
| `nova-resource-monitor` | `nova-performance-monitor` | Un solo componente |
| `nova-memory-pressure` | `nova-resource-manager` | Regole nel secondo; la misura spetta al kernel |
| `nova-performance-bench` | `nova-performance-bench` | Stesso modulo |
| Power Coordinator | `nova-power-manager` | Il primo usa il secondo |

I profili Balanced, Efficiency, Performance, Gaming, Creative e Development restano. L'adattamento automatico opera entro il profilo scelto.

"NOVA Memory Manager" indica l'insieme formato dalla memoria del kernel, che misura e applica i limiti, e dal Resource Manager, che decide le politiche in user-space.

## 5. Confronto con il lavoro già completato

**Stato:** la colonna "Situazione" descrive il codice attuale; "Intervento" e "Quando" sono proposte di Claude Code (T-04).

Questa revisione non modifica né elimina codice. Ogni intervento richiede un piano e un'approvazione propri:

| Componente | Situazione | Intervento | Quando |
|---|---|---|---|
| Memoria del kernel (0005, 0032) | Limiti per gruppo già presenti. Mancano recupero, compressione, swap e avviso di pressione | Avviso di pressione e rilascio delle cache nella tappa P2; compressione e swap, se utili, nella tappa P5 | P2 prima di P4; P5 dopo P4 |
| Processi (0009, 0011) | Si avviano e si fermano, ma non si sospendono | Sospensione cooperativa, tappa P4 | Fase 14 |
| Finestre (0050, 0054) | Una finestra a schermo intero in 4K usa 64 MiB; in Full HD circa 16 MiB | Dichiarare la risoluzione di ogni misura. In 4K poche finestre assorbono buona parte dell'obiettivo RAM di Light: valutare il rilascio delle immagini delle finestre nascoste | Fase 12 |
| Trasparenza Auto | Già automatica, con regola fissa, misura reale e scelta manuale che la blocca: è conforme | Aggiungere isteresi e tempi minimi quando l'adattamento sarà continuo | Tappa P3 |
| `nova-interaction` | Regole per applicazione, conflitti e ripristino presenti. Mancano soglie e profili per applicazione, regole disattivate e modifica dei profili iniziali | Estensione della libreria e del formato | Prima della tappa I4 |
| Servizi (0026) | Avvio su richiesta già presente: è conforme | Nessuno | — |
| Compatibilità Linux (Fase 14B) | I programmi Linux non possono salvare lo stato su richiesta | Non sospenderli automaticamente senza una garanzia equivalente | Fase 14B |

I lavori già approvati delle Fasi 11 e 12 proseguono senza variazioni.

## 6. Collocazione nella roadmap (T-05)

**Stato:** proposta di Claude Code. Nessuna tappa inizia senza il proprio checkpoint: piano, approvazione esplicita del responsabile del progetto, poi implementazione.

| Tappa | Contenuto | Fase | Prerequisiti |
|---|---|---|---|
| **P1** Misure | Suite ripetibile: tempo di avvio, RAM e CPU nei tre stati, per quanto già esistente. In QEMU serve a scoprire i peggioramenti, non a dimostrare gli obiettivi | 12 | Nessuno |
| **P2** Pressione della memoria | Conteggi per processo e gruppo, soglie e avvisi, rilascio delle cache | 13 | P1 |
| **P3** Adattamento | Hardware Profiler, Resource Monitor, Performance Controller e Display Optimizer, con isteresi, blocco manuale e registro locale | 13 | P1, compositor della Fase 12 |
| **P4** Sospensione ed edizioni | API di sospensione, Application Coordinator, manifesti delle tre edizioni, aggiunta e rimozione dei componenti | 14 | P2, Application Manager |
| **P5** Compressione e swap | Solo se le misure ne dimostrano il vantaggio, con decisione documentata su cifratura e usura del disco | 14 o successiva | P2, P4 |
| **P6** Installazione | Scelta dell'edizione e dei componenti, verifica dell'idoneità hardware | 15 | P3, P4 |
| **P7** Schede | Collaborazione tra RustyBrowser e gestione della memoria | 16 | P4 |
| **P8** AI Integrated | Runtime locale, modelli caricati su richiesta, AI Advisor Bridge | 17 | P3, P6 |
| **P9** Convalida | Obiettivi misurati su più computer reali; solo allora diventano requisiti | 19 | Le tappe precedenti approvate e svolte |

Le dipendenze sono a senso unico: P1 → P2 → P4 → P5. P4 non richiede P5: la sospensione cooperativa funziona anche senza compressione e swap. P5 viene dopo perché solo con P4 si può misurare quanta memoria resta da recuperare.

L'Allegato A, cap. 8.1, descrive un ordine diverso, quello in cui il sistema interviene mentre è in uso: lì la compressione precede la sospensione. Non è l'ordine di sviluppo. Finché P5 non esiste, il sistema salta quel passaggio; quando esiste, lo applica nella posizione prevista.

Power Coordinator e consumi su batteria seguono il Power Manager, che dipende dall'hardware fisico. Le aggiunte del cap. 3 seguono le tappe I3-I6 dell'Interaction Engine.

I documenti dell'Allegato A, cap. 13, si creano con la tappa che li riguarda. Non si creano documenti o moduli vuoti.

## 7. Questioni aperte

**Stato:** aperte. La colonna "Suggerimento" è di Claude Code e non è una decisione. Ogni questione si chiude solo con una risposta esplicita del responsabile del progetto.

| ID | Questione | Suggerimento | Quando serve |
|---|---|---|---|
| E-01 | Ordine di pubblicazione delle tre edizioni | Light e Pro insieme, perché differiscono solo per i componenti; AI Integrated dopo la Fase 17 | Fase 14 |
| E-02 | L'Allegato A elenca l'Interaction Engine solo in Pro, ma la personalizzazione è un requisito di tutto NOVA OS | Clic, gesti, regole e Impostazioni in tutte le edizioni; Edit Mode incluso da Pro e installabile in Light | Fase 13 |
| E-03 | Temi in Light: l'Allegato A li elenca solo in Pro | Lo stesso Design System; NOVA Pure incluso, gli altri due installabili | Fase 14 |
| E-04 | Light deve aggiungere e togliere componenti, ma l'Application Manager è elencato solo in Pro | Application Manager in tutte le edizioni; RustyStore facoltativo in Light | Fase 14 |
| E-05 | Accessibilità in Light: "di base, con componenti aggiuntivi" | Tastiera, contrasto, ridimensionamento e screen reader disponibili già durante l'installazione, in ogni edizione | Fase 13 |
| E-06 | Passaggio da un'edizione all'altra | Aggiunta o rimozione di componenti, senza reinstallare e senza toccare i dati | Fase 14 |

Restano da definire con prove, come indicato nell'Allegato A: valori finali di RAM e disco, hardware minimo, soglie della memoria, modelli AI e uso dello swap.

## 8. Registro revisioni

- REV19: tre edizioni, NOVA Adaptive Performance Engine, gestione progressiva della memoria e aggiunte all'Interaction Engine; proposte T-01–T-06, comprese le tappe P1-P9, e questioni aperte E-01–E-06. REV18 e tutto il contenuto precedente sono conservati integralmente.
- Nessuna di queste decisioni implica che un componente sia già implementato: l'avvio di ogni fase richiede le approvazioni previste.

---

# REV19, ALLEGATO A — Edizioni NOVA OS, profili prestazionali e adattamento automatico

## Stato della revisione
Questa revisione aggiunge l'architettura delle tre edizioni NOVA OS e i relativi obiettivi di leggerezza, prestazioni e adattamento hardware. REV19 conserva integralmente il contenuto di REV18: nessuna sezione precedente è stata eliminata o riscritta.

## 1. Decisioni approvate dall'utente

Sono approvate le seguenti scelte progettuali:

- Tre edizioni: **NOVA OS Light**, **NOVA OS Pro** e **NOVA OS AI Integrated**.
- NOVA Light include un desktop grafico minimale, non soltanto un ambiente server/terminal.
- NOVA Pro adatta automaticamente la qualità grafica e le impostazioni prestazionali all'hardware, mantenendo la possibilità di controllo e blocco manuale delle preferenze.
- NOVA AI Integrated utilizza principalmente AI locale; il funzionamento essenziale del sistema non deve dipendere dal cloud.
- NOVA Adaptive Performance Engine applica automaticamente ottimizzazioni consentite, reversibili e verificabili.
- In caso di pressione sulla RAM, NOVA adotta una strategia progressiva che può arrivare alla sospensione delle applicazioni inattive, preservandone lo stato quando possibile.
- Gli obiettivi prestazionali RAM sono **ambiziosi** e devono essere trattati come target misurabili da raggiungere, non come risultati già dimostrati.
- La distribuzione e l'installazione sono **modulari**: installazione di base contenuta e componenti aggiuntivi installabili successivamente.
- L'idoneità di NOVA AI Integrated viene valutata automaticamente durante installazione/configurazione mediante rilevamento hardware e verifica delle capacità effettive. Non si deve promettere prestazione AI locale adeguata su hardware insufficiente.

## 2. Filosofia comune alle tre edizioni

NOVA OS deve perseguire simultaneamente:

1. Consumo minimo di risorse quando il sistema è inattivo.
2. Elevata reattività quando l'utente interagisce con il sistema.
3. Funzionalità complete per l'edizione scelta, senza servizi inutilmente residenti.
4. Adattamento alle capacità reali del dispositivo.
5. Sicurezza e integrità non sacrificabili per ridurre il consumo.
6. Autonomia offline per le funzioni locali ed essenziali.
7. Architettura modulare, con servizi e componenti attivati soltanto quando necessari.

La leggerezza non è definita soltanto dalla dimensione dell'immagine d'installazione o dalla RAM dopo il boot. Deve essere misurata in più stati distinti.

### 2.1 Stati di misura obbligatori

- **Riposo profondo:** sistema acceso, nessuna applicazione utente attiva, nessuna operazione richiesta, servizi non essenziali inattivi o in modalità a basso consumo.
- **Desktop pronto:** interfaccia grafica caricata, servizi desktop necessari disponibili, nessun carico applicativo significativo.
- **Utilizzo intenso:** applicazioni e schede multiple, multitasking, carichi CPU/GPU/I/O e attività dell'utente.

I benchmark devono registrare separatamente RAM, CPU, GPU, attività I/O, consumo energetico ove misurabile, latenza e fluidità per ciascuno stato. Non confondere il riposo profondo con un desktop completamente pronto.

## 3. Architettura comune e distribuzione delle edizioni

Le tre edizioni condividono una piattaforma tecnica comune. Non devono diventare tre codebase indipendenti.

Componenti comuni:
- NOVA Kernel e HAL.
- Scheduler e Memory Manager.
- Process Manager e IPC.
- Security Core e Permission Engine.
- Driver Framework e Device Manager.
- VFS e servizi fondamentali di storage.
- Service Manager e System Orchestrator.
- API pubbliche versionate.
- Sistema di aggiornamento, integrità e recovery compatibile con l'edizione.

Le edizioni differiscono per selezione dei pacchetti, servizi installati, componenti desktop, runtime opzionali e funzionalità abilitate.

Il package/deployment system deve supportare:
- installazione minima;
- selezione dei componenti durante l'installazione;
- aggiunta e rimozione successiva di componenti compatibili;
- dipendenze esplicite e verificate;
- aggiornamento coerente dei moduli;
- nessuna rimozione automatica di dati dell'utente;
- gestione di componenti condivisi senza duplicazioni evitabili.

La rimozione di un modulo non deve compromettere servizi essenziali o dipendenze ancora utilizzate.

## 4. NOVA OS Light

### 4.1 Scopo
Edizione leggera destinata a:
- piccoli desktop e notebook;
- macchine virtuali;
- sistemi con RAM e storage limitati;
- piccoli server che richiedono anche un desktop grafico minimale;
- dispositivi compatibili con le architetture hardware supportate.

### 4.2 Componenti previsti
- Kernel e servizi fondamentali.
- Desktop Shell minimale.
- Window Manager e Compositor essenziali.
- Rendering grafico con fallback software.
- RustyFiles essenziale.
- Impostazioni fondamentali.
- Terminale e strumenti di amministrazione.
- Rete, audio e USB essenziali.
- Gestione utenti, permessi e sandbox.
- Aggiornamenti, diagnostica e recovery essenziali.
- NOVA Performance Engine in modalità leggera.
- Accessibilità di base, con componenti aggiuntivi ove necessario.

### 4.3 Componenti opzionali o non inclusi nella base
- AI locale.
- Browser completo, salvo selezione dell'utente.
- Compatibilità Linux completa e relativi runtime.
- Widget ed effetti desktop avanzati.
- Strumenti professionali non essenziali.
- Servizi di sincronizzazione o cloud, che non sono comunque obbligatori in nessuna edizione.

### 4.4 Target prestazionali preliminari
- Dimensione installazione base: **3–6 GB**.
- RAM in riposo profondo: **150–300 MB**.
- RAM con desktop pronto: **300–600 MB**.
- RAM minima da valutare per configurazioni dichiarate: **1 GB**.
- RAM consigliata: **2–4 GB**.

Questi valori sono obiettivi ambiziosi di progetto. Non sono benchmark verificati e non devono essere presentati come requisiti ufficiali finché non siano validati su configurazioni hardware pubblicate.

Il desktop Light deve restare utilizzabile, accessibile e reattivo. Non si devono ottenere consumi bassi disabilitando arbitrariamente funzioni essenziali o protezioni di sicurezza.

## 5. NOVA OS Pro

### 5.1 Scopo
Edizione desktop principale per notebook e workstation, destinata a produttività, multitasking, creatività, gaming e uso quotidiano.

### 5.2 Componenti previsti
- Tutte le funzioni di NOVA Light.
- NOVA Design System e Desktop Shell completi.
- Varianti visive NOVA Pure, NOVA Cosmic e NOVA Deep Blue.
- Personalizzazione globale e per applicazione.
- NOVA Interaction Engine e Gesture Manager.
- RustyVault.
- RustyBrowser.
- RustyStore e Application Manager.
- Compatibilità Linux installabile/modulare.
- Stack audio e grafico completo per hardware supportato.
- Multi-monitor, scaling indipendente e supporto 4K quando GPU, driver e display lo consentono.
- NOVA Performance Engine completo.
- Strumenti di accessibilità completi.

### 5.3 Adattamento grafico
NOVA Pro rileva:
- GPU e capacità del driver;
- memoria video disponibile;
- risoluzioni e refresh rate dei display;
- numero di monitor;
- capacità del compositore e backend grafico;
- carico corrente e condizioni termiche.

Può regolare automaticamente:
- animazioni ed effetti;
- trasparenze e ombre;
- qualità e complessità del rendering;
- scaling e impostazioni grafiche compatibili;
- uso della GPU e fallback software quando necessario.

L'adattamento deve essere stabile: usare soglie, isteresi, tempi minimi tra variazioni e prevenzione dell'oscillazione continua delle impostazioni. Non modificare ripetutamente risoluzione o scaling durante il lavoro. L'utente deve poter bloccare le proprie preferenze e ripristinare il comportamento automatico.

### 5.4 Target prestazionali preliminari
- Dimensione installazione: **8–14 GB**.
- RAM in riposo profondo: **250–450 MB**.
- RAM con desktop pronto: **700 MB–1,2 GB**.
- RAM minima da valutare: **4 GB**.
- RAM consigliata: **8–16 GB**.

Sono target di progetto da verificare. La dimensione effettiva dipende dai componenti selezionati, dai driver, dai runtime e dalle lingue installate.

## 6. NOVA OS AI Integrated

### 6.1 Scopo
Edizione con le funzionalità Pro e i servizi AI locali per analisi, assistenza e ottimizzazione adattiva del dispositivo.

### 6.2 Componenti
- Tutte le funzionalità NOVA Pro.
- NOVA Intelligence Core.
- NOVA Local AI Runtime.
- NOVA Resource Advisor.
- NOVA Context Engine, soggetto a permessi e controlli dell'utente.
- NOVA AI Automation.
- Integrazione con NOVA Adaptive Performance Engine.
- Gestione dei modelli locali e delle risorse CPU/GPU/NPU.
- Diagnostica e suggerimenti AI locali.

### 6.3 Principio local-first
L'AI locale è il comportamento principale dell'edizione. L'accesso a servizi cloud, ove eventualmente offerto, resta facoltativo e subordinato a consenso esplicito, con indicazione chiara dei dati trasmessi. Le funzioni essenziali del sistema non devono richiedere cloud o account NOVA.

I modelli non devono essere caricati permanentemente solo perché l'edizione è AI Integrated. Il runtime deve poter caricare, scaricare, mettere in pausa o sostituire i modelli in base a richiesta, memoria, capacità hardware, alimentazione e priorità dell'utente.

L'AI non può modificare direttamente politiche privilegiate del kernel, concedersi permessi, terminare processi protetti o ignorare limiti deterministici. Le sue raccomandazioni passano attraverso policy e servizi verificabili.

### 6.4 Valutazione automatica dell'idoneità hardware
Durante installazione e configurazione, NOVA rileva:
- quantità di RAM e memoria disponibile;
- CPU, core, istruzioni supportate e capacità di calcolo;
- GPU, VRAM, driver e backend di calcolo disponibili;
- NPU e relativi runtime, se presenti;
- storage disponibile e velocità quando misurabile;
- limiti energetici e termici;
- compatibilità del modello selezionato.

Il risultato distingue almeno:
- AI locale pienamente supportata per i modelli raccomandati;
- AI locale supportata con modelli ridotti o prestazioni limitate;
- AI locale non raccomandata sul dispositivo, con runtime disattivato o limitato.

L'installazione dell'edizione non deve essere confusa con la garanzia che ogni modello AI funzioni adeguatamente. Su hardware insufficiente, NOVA deve proporre un profilo locale ridotto, consentire di non installare modelli o lasciare i servizi AI disattivati. Non deve attivare automaticamente il cloud come sostituto.

### 6.5 Target prestazionali preliminari
- Dimensione installazione senza modelli: **10–16 GB**.
- RAM in riposo profondo: **300–500 MB**, con runtime AI e modelli scaricati dalla memoria.
- RAM con desktop pronto e AI inattiva: **800 MB–1,3 GB**.
- RAM minima da valutare: **8 GB**.
- RAM consigliata: **16–32 GB**.
- NPU o GPU dedicata: preferibile, ma non obbligatoria per tutte le funzioni AI; capacità e prestazioni devono essere verificate per modello.

Il consumo durante inferenza dipende dal modello, dalla quantizzazione, dal contesto, dal backend e dall'hardware. Non è incluso nei target di riposo.

## 7. NOVA Adaptive Performance Engine

### 7.1 Ruolo
Coordinare in modo adattivo le risorse del sistema, privilegiando la reattività delle attività in primo piano e riducendo gli sprechi quando il sistema è inattivo.

### 7.2 Moduli
- **Hardware Profiler:** rilevamento CPU, RAM, GPU, VRAM, NPU, storage, display, topologia, alimentazione e capacità driver.
- **Resource Monitor:** osservazione di CPU, RAM, pressione memoria, GPU, I/O, rete, temperature e batteria.
- **Performance Controller:** applicazione di policy deterministiche e reversibili.
- **Application Coordinator:** priorità, stato, attività e cooperazione con le applicazioni.
- **Display Optimizer:** qualità grafica, effetti, scaling e modalità di rendering.
- **Power Coordinator:** coordinamento con NOVA Power Manager.
- **AI Advisor Bridge:** ricezione di suggerimenti AI, senza attribuire all'AI privilegi diretti.

### 7.3 Modalità automatica
L'utente ha scelto l'adattamento automatico. Il motore può applicare automaticamente ottimizzazioni reversibili entro limiti di sicurezza, accessibilità e preferenze esplicite.

Deve:
- privilegiare le attività interattive in primo piano;
- evitare di degradare senza necessità attività richieste dall'utente;
- rispettare limiti termici e di alimentazione;
- utilizzare isteresi e soglie per evitare cambi continui;
- registrare localmente le modifiche rilevanti e consentire di visualizzare lo stato;
- permettere all'utente di bloccare o ripristinare le preferenze;
- non disabilitare sicurezza, isolamento o protezioni per ottenere benchmark migliori.

Le modifiche distruttive, la chiusura forzata di applicazioni, la perdita di dati o la modifica di contenuti utente richiedono autorizzazione esplicita.

## 8. NOVA Memory Manager — gestione della pressione RAM

### 8.1 Strategia progressiva
La preferenza approvata è sospendere le applicazioni inattive quando la RAM è insufficiente. La sospensione non deve essere la prima né l'unica risposta.

Ordine di intervento:
1. Recuperare cache e pagine facilmente ricostruibili, senza compromettere dati.
2. Valutare compressione della memoria, se il guadagno netto supera il costo CPU.
3. Chiedere alle applicazioni compatibili di salvare lo stato e rilasciare risorse non necessarie.
4. Scaricare o sospendere applicazioni inattive e non essenziali, preservando lo stato quando possibile.
5. Utilizzare swap opzionale o altri meccanismi di emergenza secondo configurazione, salute del dispositivo e policy.
6. Se la pressione persiste, informare l'utente e proteggere i processi essenziali; non promettere che ogni applicazione possa essere ripristinata senza perdita.

### 8.2 Sospensione cooperativa
Le applicazioni native devono poter implementare API versionate per:
- notifica di pressione memoria;
- salvataggio dello stato;
- rilascio di cache e risorse ricostruibili;
- sospensione e ripristino;
- segnalazione delle attività non interrompibili;
- recupero in caso di riavvio del processo, ove supportato.

La sospensione di un processo non garantisce da sola il recupero della memoria fisica: le pagine residenti devono essere rilasciate, compresse, ricollocate o rese recuperabili secondo il modello di memoria.

### 8.3 Protezioni
Non sospendere automaticamente, senza supporto cooperativo e controlli appropriati:
- registrazioni o produzioni audio/video in corso;
- rendering e calcoli esplicitamente richiesti;
- download e backup attivi;
- applicazioni con operazioni di scrittura non completate;
- processi critici di sistema;
- attività che l'utente ha contrassegnato come protette.

Non perdere documenti non salvati. Non terminare arbitrariamente applicazioni per raggiungere un target RAM. Se non è possibile preservare lo stato, chiedere conferma o segnalare il limite.

## 9. Browser e multitasking con molte schede

RustyBrowser deve cooperare con NOVA Memory Manager e Application Coordinator tramite API versionate.

Stati indicativi delle schede:
- attiva: priorità interattiva;
- recente: mantenuta pronta quando le risorse lo consentono;
- inattiva: riduzione di timer e attività in background;
- molto inattiva: possibilità di scaricare risorse e ripristinare la scheda;
- audio/video attivo: protezione dalla sospensione automatica;
- download attivo: attività preservata;
- contenuto non salvato o operazione critica: non sospendere forzatamente.

Il sistema deve evitare di promettere un consumo fisso per un numero arbitrario di schede: il peso dipende dai siti, dai contenuti, dagli script e dai processi isolati. I benchmark devono utilizzare pagine di test riproducibili e documentare il carico.

## 10. Prestazioni e qualità del software Rust

Rust è il linguaggio primario per kernel e componenti nativi, ma non costituisce da solo una garanzia di velocità o basso consumo.

Requisiti di implementazione:
- limitare allocazioni e copie di memoria non necessarie;
- usare strutture dati e algoritmi adeguati;
- progettare IPC con costi misurabili;
- evitare servizi residenti senza necessità;
- ridurre duplicazione di runtime e dipendenze;
- usare caricamento on-demand quando appropriato;
- profilare CPU, memoria, GPU, I/O e latenza;
- misurare frame time, input-to-display e stutter;
- mantenere test di regressione prestazionale;
- documentare compromessi tra memoria, CPU, latenza ed energia.

## 11. NOVA Performance Benchmark Suite

Creare una suite di benchmark ripetibili che misuri almeno:
- RAM dopo boot;
- RAM dopo 10 minuti di riposo profondo;
- RAM con desktop pronto;
- CPU a riposo e attività di background;
- tempi di boot e login;
- tempo di apertura delle applicazioni;
- latenza input-to-display;
- frame time e stabilità del compositore;
- consumo con 10, 30, 50 e 100 schede di test;
- multitasking con applicazioni native e Linux compatibili;
- comportamento sotto pressione RAM;
- tempo di sospensione e ripristino;
- consumo energetico su notebook quando misurabile;
- prestazioni su diverse classi hardware.

Ogni risultato deve riportare:
- modello e configurazione hardware;
- versione NOVA e build;
- driver e firmware;
- servizi e moduli installati;
- risoluzione e refresh rate;
- applicazioni e carichi di test;
- stato energetico/termico;
- metodologia, ripetizioni e margine di variabilità.

I confronti con Linux, Windows e macOS devono essere eseguiti sulla stessa macchina quando possibile, con condizioni e carichi equivalenti. Non confrontare dati raccolti su hardware o configurazioni differenti come se fossero direttamente equivalenti.

## 12. Criteri di accettazione e gestione dei target

I valori di spazio e RAM riportati in REV19 sono **target preliminari**, non requisiti ufficiali né risultati già ottenuti.

Un target può diventare requisito di release solo dopo:
- prototipo funzionante;
- benchmark ripetibili;
- test su più configurazioni hardware;
- verifica di stabilità, accessibilità e sicurezza;
- documentazione di eventuali eccezioni.

Se un target non viene raggiunto, documentare la causa e proporre ottimizzazioni misurabili. Non rimuovere funzioni di sicurezza o dati utente per rispettare un numero.

La dimensione di installazione deve essere distinta tra:
- immagine di installazione;
- spazio effettivo del sistema base;
- componenti opzionali installati;
- cache e dati variabili;
- spazio riservato ad aggiornamenti e recovery;
- modelli AI scaricati.

## 13. Documentazione e moduli da creare

Documenti tecnici:
- `NOVA_EDITIONS.md`
- `NOVA_LIGHT_EDITION.md`
- `NOVA_PRO_EDITION.md`
- `NOVA_AI_INTEGRATED_EDITION.md`
- `NOVA_ADAPTIVE_PERFORMANCE_ENGINE.md`
- `NOVA_MEMORY_MANAGER.md`
- `NOVA_APPLICATION_SUSPENSION_API.md`
- `NOVA_PERFORMANCE_BENCHMARKS.md`
- `NOVA_HARDWARE_ELIGIBILITY.md`

Moduli Rust candidati, da adattare alla struttura effettiva del repository:
- `nova-hardware-profiler`
- `nova-resource-monitor`
- `nova-performance-controller`
- `nova-application-coordinator`
- `nova-display-optimizer`
- `nova-memory-pressure`
- `nova-app-lifecycle`
- `nova-ai-advisor-bridge`
- `nova-performance-bench`

Non creare moduli vuoti o duplicati se esistono già componenti equivalenti. Prima verificare il repository e aggiornare l'architettura coerentemente.

## 14. Vincoli di sicurezza e affidabilità

- L'AI non controlla direttamente il kernel o le politiche privilegiate.
- Il controller deterministico verifica ogni suggerimento.
- Le ottimizzazioni automatiche devono essere limitate, tracciabili e reversibili.
- Nessuna sospensione deve causare perdita silenziosa di dati.
- Le attività esplicitamente richieste dall'utente devono essere protette secondo policy.
- Il sistema deve restare utilizzabile senza AI e senza rete.
- La modalità di risparmio non deve disabilitare sicurezza, sandbox o aggiornamenti critici.
- Il sistema deve funzionare anche quando GPU/NPU o driver avanzati non sono disponibili.

## 15. Registro delle decisioni REV19

Decisioni approvate:
- Tre edizioni: Light, Pro, AI Integrated.
- Light con desktop grafico minimale.
- Pro con adattamento automatico della grafica e controllo manuale.
- AI Integrated local-first.
- Adaptive Performance automatico entro policy e limiti di sicurezza.
- Gestione progressiva della pressione RAM con sospensione delle applicazioni inattive.
- Target RAM ambiziosi.
- Distribuzione e installazione modulari.
- Valutazione automatica dell'idoneità hardware per AI Integrated.

Questioni ancora da validare tramite progettazione e benchmark:
- valori finali di RAM e spazio su disco;
- hardware minimo ufficiale per ciascuna edizione;
- algoritmi e soglie esatte del Memory Manager;
- modelli AI locali supportati e relativi requisiti;
- modalità e limiti di swap;
- prestazioni effettive del compositore e dei driver su hardware reale.


---

# REV20 — Decisioni del 26 dicembre 2026

**Stato:** approvata dal responsabile del progetto il 27 dicembre 2026. Il cap. 2 contiene decisioni già prese dal responsabile del progetto; il cap. 3 raccoglie questioni aperte e non ne approva alcuna. Specifica progettuale, non implementazione.  
**Regola di continuità:** questa revisione conserva integralmente la REV19 e aggiunge le decisioni successive. Il file della REV19 rimane invariato.

## 1. Origine

Dopo la REV19 il responsabile del progetto ha preso alcune decisioni in conversazione. Questa revisione le riporta nella specifica. Dove modificano un capitolo precedente, vale la REV20.

## 2. Decisioni approvate

### 2.1 Browser

Aggiorna il cap. 22, la REV15 (cap. 4) e la questione R-01.

- Il browser si chiama **NOVA Browser**, unica eccezione ai nomi "Rusty…".
- È scritto in Rust. **Servo** mostra le pagine, isolato dal resto del sistema.
- Servo contiene SpiderMonkey, in C++: è un'eccezione alla regola del solo Rust e vale soltanto per il motore del browser.
- Obscura è escluso.
- Prima dell'adozione, Servo si prova su siti reali e i risultati si presentano al responsabile del progetto.

### 2.2 Copie di sicurezza

Le copie si conservano per **90 giorni**. L'ultima copia completa resta sempre.

### 2.3 Desktop e applicazioni native

Il piano della Fase 13 è approvato. L'approvazione non autorizza tutte le tappe: per ognuna si presenta il piano operativo, si sviluppa, si prova in QEMU e si prepara una pull request da revisionare.

Criteri aggiunti:

1. **RustyFiles.** Se una copia si interrompe, l'originale resta intatto e il file incompleto non appare mai come completo. Uno spostamento tra dischi prima copia e verifica, poi elimina.
2. **Blocco dello schermo.** È un componente fidato e separato. Prima dello sblocco nulla della sessione è visibile o raggiungibile.
3. **Scrivania.** È un processo separato: se si arresta, le finestre restano aperte e la scrivania riparte.
4. **Lettore dello schermo.** Fa parte dell'architettura fin dall'inizio.
5. **Tocco e gesti.** I documenti distinguono ciò che è provato in QEMU da ciò che richiede uno schermo tattile fisico.

### 2.4 Repository, controlli e costi

- Il repository è privato.
- I controlli si eseguono in locale. GitHub Actions si avvia solo a mano.
- Il progetto non comporta spese senza un'autorizzazione esplicita.

### 2.5 README

Ogni pull request completata aggiorna anche il README, con immagini o descrizioni. Il README riporta l'avanzamento di ogni fase e comprende solo ciò che esiste ed è provato, distinguendo QEMU dall'hardware reale.

## 3. Questioni aperte

Il responsabile del progetto può decidere ciascuna separatamente. Fino ad allora non si realizzano, oppure valgono i comportamenti provvisori descritti nelle decisioni citate.

| N. | Questione | Dove se ne parla |
|---|---|---|
| Q-01 | Chi può revocare la chiave persa o rubata di chi pubblica un'applicazione | Decisione 0118 |
| Q-02 | Indirizzo del server degli aggiornamenti, frequenza della ricerca e consenso dell'utente | Decisione 0119 |
| Q-03 | Libreria vocale del lettore dello schermo, che deve avere una licenza compatibile e l'italiano | Fase 13, ultima tappa |
| Q-04 | Diritti sui formati exFAT e NTFS, da verificare prima di distribuire il sistema | Decisioni 0116 e 0122 |
| Q-05 | Prove su un computer reale e dispositivi da usare | Fasi 7 e 15 |

Restano aperte anche le proposte T-01–T-06 e le questioni E-01–E-06 della REV19, e il nome definitivo delle applicazioni (R-03).

Le scelte tecniche fatte per delega sono nel registro `docs/decisions/README.md`, con lo stato "da rivedere". Questa revisione non le approva.
