# Avanzamento del lavoro

L'elenco di ciò che serve per finire NOVA OS, fase per fase. Da qui `cargo nova progress` calcola la statistica del [README](../README.md#avanzamento), e `cargo nova check` fallisce se le due pagine non coincidono.

**Finito** significa utilizzabile su un computer vero. Le voci vengono dalle attività della specifica REV20: Documento operativo, cap. 6; REV15, REV16, REV17 e REV18; Allegato A. L'elenco e i pesi sono una lettura del progetto, non una misura del tempo: si correggono quando il lavoro si precisa.

## Regole

| Inizio della voce | Significato | Vale |
|---|---|---:|
| `da fare` | Manca, è incompleta, oppure è provata solo su Linux | 0 |
| `QEMU`, con uno scenario | Funziona in NOVA OS in QEMU, e lo verifica lo scenario indicato | Metà |
| `completa`, con un documento | Verificata su un computer fisico. Per gli strumenti di sviluppo basta il computer su cui si usano | Intera |

- Il peso di una fase indica quanto conta nel totale: 1 preparazione, 2-3 componente circoscritto, 4 componente grande o che dipende dall'hardware, 6-8 le parti più lunghe.
- Decisioni, progetti e mockup non sono voci: conta ciò che funziona.
- Una voce realizzata in parte resta `da fare`, oppure si divide in due.
- Se si scopre un lavoro mancante si aggiunge una voce, anche se la percentuale scende.
- Lo stato di una fase lo decide il responsabile del progetto. Una fase conclusa può avere voci rinviate.

Dopo una modifica: `cargo nova progress`. Se due rami modificano la statistica, si uniscono le voci di questa pagina e si ripete il comando.

## Fase 0: Fondazioni e ambiente di sviluppo

Peso 1, conclusa.

- completa, `docs/development/strumenti.md`: strumenti installati e verificati su un computer Windows con WSL2
- completa, `docs/development/build-e-test.md`: toolchain fissata, comandi di build, test e avvio della macchina virtuale
- completa, `docs/development/ambiente-windows-wsl.md`: guida e controllo dei prerequisiti
- completa, `CONTRIBUTING.md`: controlli automatici eseguiti in locale prima di ogni unione
- da fare: preparazione di un computer nuovo da zero seguendo la guida
- completa, `tools/nova-dev/src/debugger.rs`: debug del kernel con GDB

## Fase 1: Primo avvio UEFI in QEMU

Peso 1, conclusa.

- QEMU, `uefi`: programma UEFI in Rust avviato dal firmware
- QEMU, `avvio`: immagine avviabile creata e controllata senza interventi manuali

## Fase 2: Protocollo di avvio e HAL

Peso 1, conclusa.

- QEMU, `dati`: dati di avvio con versione, controllati dal kernel, e logo sullo schermo
- QEMU, `interruzione`: gestione delle eccezioni e messaggi di errore
- QEMU, `schermo-blocco`: messaggi del kernel e motivo di un blocco leggibili sullo schermo, senza porta seriale
- QEMU, `versione-danneggiata`: caricatore di avvio proprio, in Rust, usato solo su richiesta
- da fare: NOVA Boot Manager al posto di Limine

## Fase 3: Memoria

Peso 2, conclusa.

- QEMU, `memoria`: allocatori di pagine e indirizzi, heap del kernel
- QEMU, `mappa-dati`: codice non modificabile e dati non eseguibili
- QEMU, `utente`: separazione tra kernel e programmi
- QEMU, `processo`: memoria propria di ogni programma
- QEMU, `thread-programmi`: stack occupati al primo uso
- QEMU, `servizi`: copia in scrittura della memoria di un processo
- QEMU, `servizi`: avviso a un programma quando la sua memoria supera una soglia
- da fare: swap facoltativo e configurabile

## Fase 4: Processori, interrupt e timer

Peso 2, conclusa.

- QEMU, `tempo`: interrupt, orologio, timer e lavoro rinviato
- QEMU, `processori`: più processori coordinati
- QEMU, `difese`: difese da Meltdown, Spectre e attacchi simili
- QEMU, `spegnimento`: spegnimento del computer
- QEMU, `topologia`: thread distribuiti secondo core, cache e nodi, con memoria vicina al processore che la usa
- da fare: core veloci ed efficienti, provati solo con risposte simulate
- QEMU, `sospensione-scrivania`: sospensione in memoria e ripresa, con schermo bloccato, disco, rete e tastiera
- da fare: sospensione con dischi esterni o con lo schermo del firmware, e risparmio dei dispositivi inattivi

## Fase 5: Thread, processi e scheduler

Peso 2, conclusa.

- QEMU, `thread`: thread, attese e divisione del tempo tra cinque classi
- QEMU, `isolamento`: programmi separati, anche ostili
- QEMU, `thread-programmi`: più thread nello stesso programma
- QEMU, `quote`: limiti di memoria, thread e tempo
- QEMU, `isolamento`: istruzioni AVX nei programmi, con registri separati
- QEMU, `messaggi`: un programma rinuncia per sempre a file, rete e altri servizi, e non riesce a riottenerli
- QEMU, `profili`: profili di sistema Balanced, Performance ed Efficiency, scelti nelle Impostazioni
- QEMU, `profili`: profili di sistema Gaming, Creative e Development, scelti nelle Impostazioni

## Fase 6: Comunicazione e servizi isolati

Peso 2, conclusa.

- QEMU, `messaggi`: messaggi, eventi, risorse trasferite e revocate
- QEMU, `condivisa`: memoria condivisa
- QEMU, `servizi`: servizi controllati, riavviati e avviati su richiesta

## Fase 7: Driver e dispositivi virtuali

Peso 4, conclusa.

- QEMU, `driver`: driver isolati, scelti e riavviati da un gestore
- QEMU, `iommu`: isolamento della memoria dei dispositivi con Intel VT-d
- QEMU, `schede-a-caldo`: schede PCI Express collegate e tolte a computer acceso
- QEMU, `disco`: disco virtuale
- QEMU, `disco-nvme`: dischi NVMe
- QEMU, `usb`: tastiere, mouse e tavolette USB, collegati e tolti a computer acceso
- QEMU, `iommu-amd`: isolamento della memoria dei dispositivi con AMD-Vi
- QEMU, `iommu-riservata`: aree di memoria che il firmware riserva alla scheda grafica
- QEMU, `chiavetta`: chiavette USB lette, scritte, tolte e sostituite a computer acceso
- QEMU, `usb`: concentratori USB
- QEMU, `dischi-esterni`: file di chiavette FAT letti dalla sessione, senza modificarle
- QEMU, `dischi-esterni`: file di dischi exFAT, comuni oltre i 32 GB
- QEMU, `dischi-esterni`: file di dischi NTFS, preparati con Windows
- QEMU, `dischi-esterni`: file creati, rinominati ed eliminati su chiavette FAT ed exFAT
- QEMU, `dischi-esterni`: disco cancellato e preparato da capo, in exFAT o in ext4
- QEMU, `dischi-esterni`: nome dei dischi e avviso se uno viene tolto durante una scrittura
- QEMU, `rustyfiles`: dischi esterni aperti in scrittura solo per il tempo di un'azione, così si possono togliere senza un comando
- QEMU, `audio-usb`: cuffie e casse USB
- da fare: altri dispositivi USB, come telecamere e stampanti
- QEMU, `disco-sata`: dischi SATA
- QEMU, `settori-grandi`: dischi NVMe e USB con settori da 4096 byte
- QEMU, `schede-a-caldo`: dischi NVMe collegati e tolti a computer acceso
- QEMU, `schede-a-caldo`: schede nuove ferme finché un amministratore non le autorizza
- QEMU, `schede-ricordate`: schede autorizzate per sempre e revoca, anche mentre un disco è in uso
- QEMU, `impostazioni-schede`: avviso e pagina per autorizzare e revocare le schede
- QEMU, `ps2`: tastiera e touchpad interni dei portatili, con il controller PS/2
- da fare: gesti con più dita sui touchpad dei portatili
- QEMU, `chiavetta-usb2`: porte USB dei computer senza controller 3.0 (EHCI)
- QEMU, `usb1`: tastiere, mouse e chiavette collegati ai controller USB 1.1 di tipo OHCI
- QEMU, `usb1-intel`: tastiere, mouse e chiavette collegati ai controller USB 1.1 di tipo UHCI, nei computer Intel precedenti al 2009 circa
- da fare: prese Thunderbolt e USB4
- da fare: matrice di compatibilità con computer fisici

## Fase 8: Archiviazione, filesystem e libreria standard

Peso 3, conclusa.

- QEMU, `file`: filesystem ext4 e servizio dei file con permessi
- QEMU, `volumi`: applicazioni che continuano a usare i file quando il servizio riparte
- QEMU, `volumi`: gestore dei volumi
- QEMU, `std`: libreria standard di Rust e primo programma di terze parti
- QEMU, `installazione-cifrata`: documenti cifrati, aperti con una frase a ogni accensione
- QEMU, `riparazione-cifrata`: cambio della frase e riparazione dei documenti cifrati (il cambio in `installazione-cifrata`)
- da fare: revisione esperta della cifratura del disco
- QEMU, `recupero`: controllo completo di un filesystem ext4 danneggiato e riparazione che non elimina nulla
- QEMU, `recupero`: elenco dei file che un disco danneggiato farebbe perdere
- QEMU, `recupero`: copia su un altro disco dei file ancora leggibili, con un rapporto
- QEMU, `recupero`: eliminazione delle parti irrecuperabili, con una conferma per ogni file
- QEMU, `riparazione-esterna`: servizio che esamina, recupera e ripara un disco esterno per conto di una finestra
- QEMU, `rustydisks`: RustyDisks, finestra che controlla e ripara un disco esterno con una conferma per ogni parte irrecuperabile
- QEMU, `dischi-esterni`: volumi creati ed eliminati su un disco esterno
- QEMU, `riparazione-esterna`: volume ext4 allungato nello spazio libero che lo segue
- QEMU, `rustydisks`: finestra per allungare un volume, con la scelta della lunghezza
- QEMU, `rustydisks`: finestra per dividere un disco esterno in volumi, con il contenuto mostrato prima di eliminarne uno
- QEMU, `rustydisks`: nome di un volume nuovo

## Fase 9: Servizi di base, identità e sicurezza

Peso 3, conclusa.

- QEMU, `sistema`: avvio dal disco, servizi con dipendenze e registro delle operazioni
- QEMU, `identita`: utenti, password e sessioni
- QEMU, `permessi`: applicazioni isolate, permessi e segreti
- QEMU, `primo-avvio`: finestra che chiede i permessi all'utente
- QEMU, `avvio-protetto`: con Secure Boot e chiavi di prova partono solo programma di scelta, caricatore, configurazione, kernel e moduli autentici
- QEMU, `avvio-protetto`: servizi e programmi del volume del sistema controllati prima di usarli
- da fare: Secure Boot nelle versioni pubblicate, nell'installazione e nella chiavetta, con la chiave definitiva
- QEMU, `rustysecurity-protetto`: RustySecurity riconosce se Secure Boot è attivo

## Fase 10: Rete

Peso 4, conclusa.

- QEMU, `rete`: scheda Ethernet virtuale, TCP e indirizzo automatico
- QEMU, `permessi`: UDP, IPv6 e nomi DNS
- QEMU, `permessi`: rete, rete locale e connessioni in ingresso solo con il permesso
- QEMU, `rete-intel`: driver per le schede Intel 82574L e 82576
- QEMU, `rete-realtek`: driver per le schede Realtek, provato con la sola 8139C+
- QEMU, `schede-a-caldo`: schede di rete collegate e tolte senza chiudere le connessioni
- da fare: schede di rete dei computer attuali, provate su hardware
- QEMU, `wifi`: Wi-Fi con WPA2, con una scheda simulata e un router Linux
- QEMU, `wifi`: Wi-Fi con WPA3, con una scheda simulata e un router Linux
- da fare: driver per la scheda Wi-Fi Realtek RTL8821CE, scritto e provato solo su Linux con una scheda simulata
- QEMU, `wifi`: 802.11n in ricezione, con gruppi di messaggi rimessi in ordine e il router Linux a 65 Mbit/s, con una scheda simulata
- da fare: velocità Wi-Fi oltre 54 Mbit/s con una scheda vera, anche in trasmissione
- QEMU, `impostazioni-wifi`: reti Wi-Fi nelle Impostazioni e nei Controlli rapidi, con le password conservate
- da fare: Bluetooth
- QEMU, `vpn`: collegamento WireGuard in un programma separato, con il traffico fermo se la VPN cade
- QEMU, `vpn`: chiavi della VPN conservate cifrate, con la conferma di un amministratore e il registro
- QEMU, `impostazioni-vpn`: VPN aggiunta da un file nelle Impostazioni e accesa dai Controlli rapidi
- QEMU, `permessi`: firewall con regole e reti pubbliche o private
- QEMU, `permessi`: connessioni cifrate TLS 1.3, con la verifica del server
- QEMU, `nomi-cifrati`: nomi DNS cifrati con il server scelto da un amministratore, mai in chiaro
- QEMU, `wifi`: indirizzo della scheda Wi-Fi diverso in ogni rete, oppure quello del costruttore se lo si sceglie
- QEMU, `browser-nome-nascosto`: nome del sito nascosto a chi osserva la rete, con NOVA Browser e i siti che lo permettono
- QEMU, `permessi`: certificati revocati riconosciuti nelle connessioni cifrate, con l'elenco pubblicato dall'autorità: archivi, ora dalla rete, nomi cifrati e siti
- da fare: Network Performance Engine

## Fase 11: Audio

Peso 2, conclusa.

- QEMU, `audio`: riproduzione, registrazione, volumi ed effetti di più programmi
- QEMU, `permessi`: microfono solo con il permesso, suoni di sistema riprodotti su richiesta
- QEMU, `identita`: preferenze dei suoni di ogni utente
- QEMU, `audio-hda`: driver per le schede Intel HDA, presenti in quasi tutti i computer
- da fare: schede audio provate su hardware, con ritardo misurato
- QEMU, `audio-usb`: suono che passa alle cuffie USB appena collegate, e torna indietro quando si tolgono
- QEMU, `audio-usb`: dispositivo audio scelto tra quelli collegati, con il nome
- da fare: audio Bluetooth
- QEMU, `permessi`: suoni di avvio, spegnimento, accesso, uscita, rete ed errori
- QEMU, `suoni-guasto`: suoni ripresi dopo un guasto del servizio audio
- QEMU, `servizi-ritrovati`: rete e audio ritrovati dalla sessione dopo un guasto
- QEMU, `versione-nuova`: suono di un aggiornamento completato
- QEMU, `versione-errata`: suono di un aggiornamento fallito
- QEMU, `interazione-usb`: suoni dei dischi USB collegati, tolti e non riconosciuti
- QEMU, `copie`: suoni delle copie di sicurezza, riuscite e fallite
- QEMU, `impostazioni-suoni`: pagina delle Impostazioni per scegliere e ascoltare i suoni di sistema
- QEMU, `suoni-scrivania`: suoni di finestre, menu, volume, avvisi, copie, conferme e Cestino
- QEMU, `suoni-scrivania`: volumi dei suoni pareggiati
- QEMU, `suoni-spenti`: riavvio e spegnimento senza attese quando i suoni sono spenti o il computer è in silenzio
- QEMU, `accesso`: suoni richiesti quando lo schermo si blocca e si sblocca
- QEMU, `sospensione-scrivania`: suoni di sospensione e risveglio
- da fare: suoni degli altri 7 eventi, di batteria, alimentatore e Bluetooth

## Fase 12: Schermo, finestre e input

Peso 4, conclusa.

- QEMU, `schermo`: scheda grafica virtuale
- QEMU, `finestre`: servizio grafico con finestre isolate
- QEMU, `interazione`: finestre usate con mouse, tastiera e tocco
- QEMU, `riservatezza`: permessi per schermo e appunti, ripresa dopo un guasto
- QEMU, `due-schermi`: più schermi e ingrandimenti
- da fare: prima scheda grafica fisica con accelerazione
- da fare: tastiere, mouse, touchpad e schermi tattili fisici

## Fase 13: Desktop e applicazioni native

Peso 8, in corso.

- QEMU, `componenti`: componenti delle applicazioni nei tre temi
- QEMU, `impostazioni`: selezione del testo nei campi, con copia e incolla tra applicazioni
- QEMU, `preferenze`: preferenze di ogni utente, tema comune di applicazioni, cornici e sfondo
- QEMU, `impostazioni`: trasparenza di finestre e pannelli, automatica secondo la velocità del computer
- QEMU, `scrivania`: barra, dock, menu e ripartenza della scrivania dopo un guasto
- QEMU, `scrivania`: icone del dock che crescono al passaggio del puntatore
- QEMU, `anteprime`: anteprime delle finestre di un'applicazione fermandosi sulla sua icona nel dock
- QEMU, `dock`: dock in tre parti, con l'elenco delle applicazioni, le finestre ridotte a icona in miniatura e il Cestino
- QEMU, `dock`: applicazioni aggiunte al dock, riordinate e tolte trascinandole, con mouse e dita
- QEMU, `dock`: cartelle e documenti trascinati da RustyFiles al dock e al Cestino, con mouse e dita
- QEMU, `schermo-intero`: finestre a schermo intero, con barra e dock che tornano fermandosi sul bordo, e un clic dato di passaggio
- da fare: sei anteprime grandi del dock fluide in 4K anche mentre una finestra cambia per intero, su un computer fisico
- QEMU, `anteprime`: chiusura di una finestra dalla sua anteprima nel dock, e anteprime aperte dalla tastiera
- QEMU, `launcher`: launcher, ricerca, applicazioni preferite, riavvio e spegnimento dalla scrivania
- QEMU, `launcher`: ricerca delle singole impostazioni dal launcher, che apre la pagina giusta
- QEMU, `ricerca`: ricerca di applicazioni, impostazioni e comandi sopra a ogni finestra
- QEMU, `ricerca-documenti`: documenti per nome nella ricerca sopra alle finestre
- QEMU, `notifiche`: notifiche delle applicazioni e del sistema, silenziose a scelta
- QEMU, `controlli`: Controlli rapidi, con rete, volume e Non disturbare
- da fare: luminosità, Bluetooth e batteria nei Controlli rapidi
- QEMU, `desktop`: desktop virtuali, con finestre spostate dall'uno all'altro
- QEMU, `desktop`: panoramica delle finestre, con anteprime che la scrivania non può leggere
- QEMU, `desktop`: finestre affiancate con tastiera o mouse
- QEMU, `desktop`: finestre ridotte a icona e richiamate da dock e panoramica
- QEMU, `desktop`: pulsanti delle finestre a sfera di vetro, a sinistra o a destra del titolo
- QEMU, `desktop`: comparsa graduale di finestre e menu, che si può ridurre o spegnere
- QEMU, `desktop`: dissolvenza di ciò che si chiude e del cambio di desktop
- QEMU, `accesso`: schermata di accesso e blocco dello schermo, anche durante un guasto
- QEMU, `inattivita`: blocco automatico dopo un periodo di inattività
- QEMU, `inattivita`: schermo spento quando nessuno usa il computer
- QEMU, `impostazioni`: RustySettings, con aspetto, dock e permessi delle applicazioni
- QEMU, `impostazioni`: pagina Account, per cambiare la propria password
- QEMU, `impostazioni`: gestione degli altri utenti da parte di un amministratore
- QEMU, `impostazioni-rete`: pagina Rete, con indirizzi, fiducia nella rete e applicazioni bloccate
- QEMU, `ingrandimento`: ingrandimento di tutto lo schermo, a scelta di ogni utente
- QEMU, `ingrandimento`: RustySettings, pagina degli schermi e del loro spegnimento
- QEMU, `impostazioni-suoni`: volume di tutto il computer nella pagina Suoni
- QEMU, `impostazioni-suoni`: altoparlanti e microfono scelti nella pagina Suoni
- QEMU, `scelta-file`: finestra di sistema per scegliere un file, usata per i propri suoni
- QEMU, `rustyfiles`: RustyFiles, con schede, ricerca, copie verificate, annullamento e Cestino
- QEMU, `rustyfiles`: RustyFiles, scrittura sui dischi esterni
- QEMU, `rustyfiles`: RustyFiles, anteprime delle immagini
- QEMU, `rustyfiles`: RustyFiles, preparazione di un disco vuoto o danneggiato, con un nome
- QEMU, `rustyfiles`: RustyFiles, archivi ZIP creati ed estratti
- QEMU, `rustyfiles`: RustyFiles, file trascinati con il mouse
- QEMU, `rustyfiles`: RustyFiles, miniature delle fotografie nell'elenco
- QEMU, `terminale`: RustyTerminal, per le applicazioni per Linux da riga di comando
- QEMU, `shell`: shell di NOVA OS compatibile con bash, che esegue script
- QEMU, `shell-dal-vivo`: la shell di NOVA OS in RustyTerminal, da usare dal vivo
- QEMU, `shell-dal-vivo`: comandi di base per i file da usare nella shell
- QEMU, `terminale-strumenti`: programmi per Linux da terminale con più memoria e la rete solo se concessa
- QEMU, `shell-dal-vivo`: applicazioni installate aperte dalla shell scrivendone il nome
- QEMU, `appunti-condivisi`: testo copiato, tagliato e incollato tra NOVA OS e il computer che lo ospita in una finestra
- QEMU, `cronologia-appunti`: cronologia degli appunti dall'accesso, con una scorciatoia
- QEMU, `componenti`: annullare e ripetere con la tastiera nei campi di testo
- QEMU, `schermata`: RustyShot, immagini dello schermo salvate in PNG
- QEMU, `schermata`: RustyShot, una parte dello schermo scelta con il mouse e con la tastiera
- QEMU, `schermata`: finestra di sistema per scegliere dove salvare un file
- QEMU, `schermata`: molte applicazioni aperte insieme, con la memoria occupata solo quando serve
- QEMU, `rustyphotos`: RustyPhotos, finestra che mostra le immagini dei documenti, aperta anche da RustyFiles
- QEMU, `rustyphotos`: immagini ingrandite con due dita
- QEMU, `monitor`: RustyMonitor, con processore e memoria di ogni applicazione
- QEMU, `rustysecurity`: RustySecurity, con le protezioni del computer e il registro delle operazioni letto da un amministratore
- QEMU, `rustysecurity`: parole cercate nel registro delle operazioni
- QEMU, `interazione`: riconoscimento dei gesti in un servizio separato, che può ripartire
- QEMU, `gesti`: profili e gesti scelti da ogni utente nelle Impostazioni
- QEMU, `gesti`: tempo del doppio clic e movimento tollerato in ogni applicazione, a scelta dell'utente
- QEMU, `lettore`: lettore dello schermo, che segue il componente in uso anche a schermo bloccato
- QEMU, `voce`: voce italiana del lettore dello schermo, che si accende anche prima dell'accesso
- QEMU, `voce-naturale`: voce naturale del lettore dello schermo, con quella di prima come riserva
- QEMU, `audio`: suoni di sistema più bassi mentre parla il lettore dello schermo
- QEMU, `scorciatoie`: scorciatoie da tastiera scelte da ogni utente
- QEMU, `scorciatoie`: tastiera italiana o americana, a scelta di ogni utente e alla schermata di accesso
- QEMU, `scorciatoie`: tastiere britannica, francese, spagnola e tedesca, con i tasti morti
- QEMU, `scorciatoie`: tastiera greca, con il passaggio alle lettere latine da tastiera o dalla barra, e lettere greche, cirilliche e dell'Europa centrale in ogni finestra
- QEMU, `scorciatoie`: tastiere ebraica e araba, con testo, cursore e selezione da destra a sinistra
- QEMU, `caratteri`: pacchetti di caratteri da installare a parte, letti una volta e prestati a tutte le applicazioni
- QEMU, `scritture`: testi cinesi, giapponesi e coreani nelle finestre delle applicazioni
- QEMU, `scritture-scrivania`: testi cinesi, giapponesi e coreani nei titoli delle finestre, nella scrivania e nel terminale
- da fare: scrittura di cinese, giapponese e coreano
- QEMU, `gesti`: velocità del puntatore a scelta dell'utente
- QEMU, `fuso-orario`: fuso orario di ogni utente e ora legale per orologio, aspetto automatico e date
- QEMU, `fuso-orario`: data e ora del computer regolate da un amministratore
- QEMU, `ora-di-rete`: data e ora dalla rete
- QEMU, `gesti`: clic sul titolo delle finestre a scelta dell'utente
- QEMU, `gesti`: profili di interazione salvati in un file, da copiare su un altro computer
- QEMU, `gesti`: operazione e durata della pressione prolungata su dock e barra, a scelta dell'utente
- QEMU, `gesti`: due gradi di pressione, con l'indicazione di ciò che succede rilasciando
- QEMU, `gesti`: anello che mostra il tempo della pressione
- QEMU, `gesti`: gesti diversi in una sola applicazione
- QEMU, `disposizione`: Edit Mode per posizione, dimensione e ordine del dock
- QEMU, `disposizione`: applicazioni del dock riordinate con il trascinamento
- QEMU, `disposizione`: Edit Mode per nascondere parti di barra, launcher e Controlli rapidi
- QEMU, `disposizione`: Edit Mode per l'ordine delle parti di barra, launcher e Controlli rapidi
- QEMU, `disposizione`: Edit Mode per la posizione della barra
- da fare: verifica dell'accessibilità con chi usa davvero un lettore dello schermo
- QEMU, `memoria-piena`: applicazioni che liberano memoria quando sta finendo, prima quelle nascoste
- QEMU, `memoria-piena`: notifica della memoria quasi piena, con le applicazioni che ne usano di più
- da fare: sospensione delle applicazioni inattive, compressione della memoria
- da fare: NOVA Adaptive Performance Engine

## Fase 14: Pacchetti, applicazioni e aggiornamenti

Peso 3, conclusa.

- QEMU, `pacchetti`: applicazioni firmate installate, aggiornate e rimosse, anche dopo il cambio della chiave di chi le pubblica
- QEMU, `archivio`: applicazioni e aggiornamenti dalla rete
- QEMU, `aggiornamento`: nuova versione del sistema firmata, con avvio di prova
- QEMU, `aggiornamento-rete`: ricerca e scaricamento delle nuove versioni del sistema, con ripresa dopo un'interruzione
- QEMU, `versione-errata`: ritorno automatico alla versione precedente
- QEMU, `rustystore`: RustyStore, con archivi aggiunti dall'utente, installazione con ciò che serve e aggiornamenti
- QEMU, `archivio`: più applicazioni scaricate e installate insieme
- QEMU, `rustystore`: installazione senza riscrivere la password, a scelta di un amministratore
- da fare: archivio ufficiale di NOVA OS
- QEMU, `kit`: applicazione creata, provata, compilata e firmata senza rete con il kit per gli sviluppatori, poi installata e usata
- QEMU, `kit`: suono e microfono per chi scrive applicazioni
- QEMU, `kit`: appunti e immagini dello schermo per chi scrive applicazioni
- QEMU, `kit`: servizi per chi scrive applicazioni
- QEMU, `impostazioni-applicazioni`: applicazioni installate, aggiornate e rimosse dalle Impostazioni con un file
- QEMU, `impostazioni-aggiornamenti`: nuova versione del sistema installata dalle Impostazioni con un file
- QEMU, `aggiornamento-rete`: ricerca giornaliera delle nuove versioni, solo con il consenso dell'utente
- QEMU, `impostazioni-ricerca`: domanda al primo avvio, scelta nelle Impostazioni e avviso per la ricerca giornaliera
- da fare: prima versione pubblicata su GitHub Releases, con licenza e chiave definitive
- da fare: edizioni Light e Pro

## Fase 14B: Compatibilità con Linux

Peso 3, conclusa.

- QEMU, `linux`: programmi statici da riga di comando
- QEMU, `linux-dinamico`: librerie dinamiche
- QEMU, `linux-rete`: rete
- QEMU, `linux-strumenti`: strumenti come `git` e `python`
- QEMU, `linux-pacchetti`: programmi Linux installati come applicazioni
- QEMU, `linux-terminale`: shell ed editor da un terminale
- QEMU, `linux-finestre`: programmi con finestre, con il protocollo Wayland
- QEMU, `linux-finestre`: trascinamento dentro la stessa finestra, con mouse e dito
- QEMU, `wordcraft`: WordCraft ufficiale, che disegna con Vulkan eseguito dal processore, copia, incolla e salva nei documenti
- QEMU, `gridcraft`: GridCraft ufficiale calcola e salva un foglio, dalla finestra di sistema
- QEMU, `deckcraft`: DeckCraft ufficiale crea e salva una presentazione
- QEMU, `pdfcraft`: PDFCraft ufficiale apre un PDF dell'utente
- QEMU, `photocraft`: le altre quattordici applicazioni ufficiali di ArtCraft si aprono e, tranne StencilCraft, si chiudono, ognuna con lo scenario che ha il suo nome
- da fare: documenti veri nelle altre quattordici applicazioni di ArtCraft e chiusura di StencilCraft
- QEMU, `notepadrr`: NotepadRR ufficiale salva un testo, con il portale di Linux per scegliere un file
- QEMU, `linux`: programmi formati da più processi, che si scambiano messaggi con file allegati e usano la stessa memoria
- QEMU, `linux`: processi di un programma Linux senza file né rete, con il recinto del kernel e i filtri di `seccomp`
- QEMU, `rscode`: RSCode ufficiale apre una cartella, avvia le estensioni, modifica un file e lo salva
- QEMU, `codium`: VSCodium ufficiale apre una cartella, modifica un file, lo salva e avvia una shell nel terminale interno, con la protezione di Chromium accesa
- QEMU, `brave`: Brave ufficiale apre un sito con la protezione di Chromium accesa, scarica un file e riproduce un film con il suono
- da fare: siti veri in Brave, su un computer vero
- QEMU, `codium-git`: VSCodium in italiano, con Git ed estensioni installate da un file
- da fare: debug in VSCodium; estensioni nuove, Git e debug in RSCode
- QEMU, `claude-code`: Claude Code ufficiale in RustyTerminal, fino alla richiesta di accesso
- da fare: Claude Code con un account vero, che risponde e modifica un file
- QEMU, `trascinamento`: trascinamento tra i programmi con finestre e le altre applicazioni, testi nei due versi e documenti da RustyFiles
- da fare: accelerazione grafica per i programmi con finestre
- QEMU, `linux-audio`: suono e microfono, con le interfacce ALSA, OSS e PulseAudio
- da fare: altre periferiche, come videocamere e controller di gioco

## Fase 15: Installazione, riparazione e copie di sicurezza

Peso 3, in corso.

- QEMU, `supporto`: installazione da un supporto avviabile su un disco vuoto
- QEMU, `supporto-usb`: installazione da una chiavetta USB, senza toccare le altre
- QEMU, `installazione`: installazione accanto a un altro sistema
- QEMU, `recupero`: riparazione di un disco che non si avvia
- QEMU, `installazione-guidata`: programma grafico di installazione, con la scelta del disco e la conferma di ciò che si perde
- QEMU, `riparazione-guidata`: programma grafico di riparazione, con una conferma per ogni correzione
- QEMU, `riparazione-guidata`: documenti copiati su un disco USB da un computer che non si avvia
- QEMU, `installazione-voce`: installazione con la sola tastiera e la voce del lettore dello schermo
- QEMU, `sistema-usb`: sistema avviato da una chiavetta USB, che riprende se viene tolta e ricollegata
- QEMU, `portatile`: file per una chiavetta con il sistema completo, che conserva utenti e file
- QEMU, `portatile-bios`: la stessa chiavetta nei computer senza firmware UEFI, con processori senza numeri casuali
- QEMU, `supporto-bios`: installazione e riparazione sul disco dei computer senza firmware UEFI, che occupa tutto il disco
- da fare: aggiornamenti nei computer senza firmware UEFI, dove parte sempre la prima versione
- QEMU, `copie`: copie di sicurezza automatiche su un disco esterno ext4
- QEMU, `impostazioni-copie`: scelta del disco delle copie e ripristino dei documenti dalle Impostazioni
- QEMU, `impostazioni-copie`: ripristino di un singolo file dalle copie di sicurezza
- da fare: installazione provata su computer fisici

## Fase 16: Browser e gestore delle password

Peso 8, in corso.

- QEMU, `motore`: Servo su NOVA OS come motore isolato di NOVA Browser, con immagine, clic, testo, scorrimento e collegamenti
- QEMU, `motore-isolato`: guasti del motore, che il programma supera riavviandolo
- QEMU, `browser`: finestra di NOVA Browser, con pagine proprie, moduli, cronologia, tocco e ingrandimento
- QEMU, `browser-siti`: siti simulati cifrati, accesso, certificati sbagliati, separazione tra siti, rete di casa e cavo staccato
- QEMU, `browser-siti`: più schede nella stessa finestra, anche aperte da una pagina
- QEMU, `browser-siti`: impostazioni del browser, con motore di ricerca a scelta ed eliminazione di cookie, dati e copie
- QEMU, `browser-siti`: notifiche dei siti, con un permesso per ciascuno
- QEMU, `browser-siti`: un motore isolato per ogni sito, con i soli cookie di quel sito
- QEMU, `browser-siti`: permessi per sito, per suono, altre schede, file e accesso ricordato
- QEMU, `browser-siti`: preferiti, conservati dopo la chiusura
- QEMU, `browser`: testo cercato in una pagina
- QEMU, `browser`: pagine ingrandite e rimpicciolite
- QEMU, `browser-siti`: file scaricati dai siti e salvati dove vuole l'utente
- QEMU, `browser-video`: audio e video nei formati liberi
- QEMU, `browser-video`: film consegnati a tratti dalla pagina, come fa YouTube
- QEMU, `browser-cronologia`: cronologia conservata e cifrata, con ricerca ed eliminazione per pagina, sito o periodo
- QEMU, `browser-siti`: Web Shield, che ferma i tracciatori e avvisa dei nomi ingannevoli
- QEMU, `browser-veri`: siti reali provati
- QEMU, `rustyvault`: RustyVault, con archivio cifrato, password principale, chiave di recupero e blocco automatico
- da fare: revisione esperta della cifratura di RustyVault
- QEMU, `browser-password`: password di RustyVault proposte nel browser, solo per lo stesso sito
- QEMU, `rustyvault-copia`: archivio di RustyVault ripreso da una copia, che si rifiuta se è alterata o se la password è sbagliata

## Fase 17: AI facoltativa

Peso 6, non iniziata.

- QEMU, `intelligenza`: NOVA Intelligence Core e Context Engine
- QEMU, `intelligenza`: AI locale
- QEMU, `assistente`: assistente
- QEMU, `consigli`: consigli su risorse e sicurezza, con regole fisse
- QEMU, `intelligenza`: permessi e riservatezza dell'AI
- QEMU, `riordino`: automazioni
- da fare: AI nel cloud, facoltativa
- QEMU, `kit`: strumenti per sviluppatori
- da fare: edizione AI Integrated

## Fase 18: ARM64

Peso 4, non iniziata.

- QEMU, `arm64-avvio`: avvio e HAL
- QEMU, `arm64-processori`: memoria, interrupt e più processori
- QEMU, `arm64-isolamento`: programmi isolati, chiamate di sistema e difese dall'esecuzione speculativa
- da fare: interrupt dei dispositivi, sospensione e core di tipo diverso
- QEMU, `arm64-driver`: driver
- QEMU, `arm64-iommu`: isolamento dei dispositivi con SMMU
- QEMU, `arm64-linux-pacchetti`: programmi per Linux su ARM64
- QEMU, `arm64-sistema`: sistema completo in emulazione
- QEMU, `arm64-aggiornamento`: installazione, aggiornamenti e Secure Boot su ARM64
- QEMU, `arm64-kit`: applicazioni e kit di sviluppo per più architetture
- da fare: prove su dispositivi fisici

## Fase 19: Qualità, sicurezza, distribuzione e supporto

Peso 6, non iniziata.

- da fare: sistema completo avviato su un primo computer fisico
- da fare: prove su più computer fisici ed elenco pubblico dei modelli
- completa, `docs/development/prove-con-dati-alterati.md`: prove con dati alterati su formati, rete, messaggi, terminale e risposte dei dispositivi
- QEMU, `chiamate`: programmi che chiamano il kernel a caso, da più processori insieme
- completa, `docs/decisions/0167-controllo-delle-librerie.md`: vulnerabilità note, licenze e provenienza delle librerie esterne
- da fare: revisione di sicurezza esterna
- da fare: prestazioni, energia e accessibilità misurate
- completa, `docs/decisions/0168-versioni-riproducibili.md`: programmi riproducibili, identici se si compila di nuovo lo stesso codice
- da fare: versioni firmate con una chiave definitiva
- da fare: licenza e canale per le vulnerabilità
- da fare: distribuzione pubblica, documentazione per l'utente e supporto
