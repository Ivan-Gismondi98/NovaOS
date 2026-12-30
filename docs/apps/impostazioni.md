# Impostazioni

RustySettings, l'applicazione con cui si scelgono l'aspetto e i suoni di NOVA OS, e che cosa può usare ogni applicazione. Le scelte e i motivi sono nella [decisione 0104](../decisions/0104-rustysettings-e-applicazioni-del-sistema.md).

![Le Impostazioni di NOVA OS: pagina Aspetto in NOVA Pure e permessi di un'applicazione in NOVA Deep Blue, con il dock a sinistra](../design/prototipo/nova-os-impostazioni.jpg)

*Schermate reali in QEMU, affiancate. Le applicazioni nell'elenco dei permessi sono di prova.*

Si aprono dal launcher, dal menu dell'utente o con Sistema+I. Ogni scelta vale subito, per tutte le finestre aperte, e resta dopo il riavvio.

## Pagine

| Pagina | Contenuto |
|---|---|
| Aspetto | Modalità chiara, scura o automatica con i suoi orari; tema scuro; colore; contrasto; dimensione del testo; animazioni; trasparenza |
| Scrivania | Posizione e dimensione del dock, lato dei pulsanti delle finestre, blocco automatico dello schermo |
| Schermi ed energia | Risoluzione, frequenza e ingrandimento di ogni schermo collegato; [dimensione di tutto](../decisions/0170-ingrandimento.md); [spegnimento automatico](../decisions/0171-spegnimento-dello-schermo.md); [profilo di sistema](../decisions/0285-profili-di-sistema.md) |
| [Interazione e gesti](../design/NOVA_INTERACTION_SETTINGS.md) | Profilo, scorrimento naturale, velocità del puntatore, tempo del doppio clic con una riga di prova, clic sul titolo delle finestre, pressione prolungata su dock e barra, durata delle pressioni, movimento tollerato, operazione di ogni gesto con tre o quattro dita, profili salvati |
| [Tastiera](../design/NOVA_INTERACTION_SETTINGS.md#scorciatoie) | Disposizione dei tasti, tra dodici, e scorciatoie delle operazioni del sistema |
| Suoni | Volume e silenzio di tutto il computer e dei suoni di sistema, altoparlanti e microfono da usare, profilo, ogni evento con un interruttore, l'ascolto e un proprio file al posto del suono |
| Applicazioni e permessi | Per ogni applicazione installata, la versione, i permessi che chiede, il motivo e un interruttore. Un amministratore [ne installa e ne rimuove](#installare-applicazioni) |
| [Intelligenza artificiale](../ai/ai-locale.md) | Accensione, modello da usare, una domanda di prova, che cosa può leggere e ricordare |
| [Rete](#rete) | Stato e indirizzi, rete pubblica o privata, applicazioni bloccate |
| [Wi-Fi](#wi-fi) | Rete in uso, reti vicine, reti conservate |
| Account | Nome e tipo di utente, cambio della propria password; per un amministratore, gli altri utenti |
| [Data e ora](#data-e-ora) | Fuso orario; per un amministratore, data e ora del computer, anche da un server in rete |
| [Copie di sicurezza](#copie-di-sicurezza) | Disco delle copie, chiave di recupero, copia immediata e documenti da ripristinare |
| Informazioni | Versione e architettura |

Aspetto, Scrivania, Schermi ed energia, Interazione e gesti, Tastiera, Suoni e Data e ora hanno un pulsante che riporta ai valori iniziali le sole scelte di quella pagina. Il campo Cerca, a sinistra, trova un'impostazione per nome o per argomento, per esempio «microfono» o «vista».

Risoluzione e frequenza sono quelle indicate dallo schermo e non si possono ancora cambiare. La pagina si aggiorna da sola quando si collega o si scollega uno schermo.

![Pagina Schermi ed energia delle Impostazioni in NOVA Deep Blue: tra sei profili di sistema è scelto Giochi, con la spiegazione di che cosa cambia](../design/prototipo/nova-os-profili-di-sistema.jpg)

*Schermata reale in QEMU.*

Accanto alla trasparenza la pagina mostra quanto tempo richiede un'immagine a schermo intero con e senza, misurato su quel computer, e che cosa ha deciso la scelta Auto.

![Le Impostazioni di NOVA OS in NOVA Cosmic con la trasparenza: dietro a finestra, barra e dock si intravede lo sfondo sfocato](../design/prototipo/nova-os-trasparenza.jpg)

*Schermata reale in QEMU. I tempi sono quelli della macchina virtuale, molto più lenta di un computer.*

Se una modifica non riesce, la pagina torna com'era e dice perché.

## Suoni

![Pagina Suoni: volume, silenzio, profili ed eventi in NOVA Pure, e testo al 150% in NOVA Deep Blue](../design/prototipo/nova-os-suoni.jpg)

In alto c'è il volume di tutto il computer, lo stesso dei [Controlli rapidi](scrivania.md#controlli-rapidi), riletto ogni due secondi. Vale per tutti gli utenti e torna al massimo a ogni accensione. Il resto cambia le preferenze dei [suoni di sistema](../audio/suoni-di-sistema.md#preferenze), non musica e video.

Con più di un'uscita audio si sceglie quale usare, e lo stesso vale per il microfono; con una sola la pagina non lo chiede. La scelta automatica dice quale dispositivo usa in quel momento. I dispositivi USB hanno il proprio nome; le schede del computer non ne hanno, e se sono più di una si distinguono con un numero. La scelta vale per tutti gli utenti finché il dispositivo resta collegato, e si perde riavviando: i motivi sono nella decisione [0187](../decisions/0187-scelta-del-dispositivo-audio.md). L'elenco si rilegge insieme al volume, quindi un paio di cuffie appena collegate compare da solo.

- Accendere o spegnere un evento passa al profilo Personalizzato.
- Gli eventi che nessuna parte del sistema segnala ancora sono sotto «Non ancora in uso». Si possono già scegliere e ascoltare.
- L'altoparlante accanto a un evento ne fa sentire il suono, anche se è spento. In silenzio, o senza un'uscita audio, la pagina spiega perché non si sente.
- Tornare ai valori iniziali richiede una conferma.

Con la nota accanto a un evento si sceglie un proprio file WAV, nella finestra di sistema: le Impostazioni ne ricevono una copia e non leggono i documenti. Il file originale non cambia, e la freccia che prende il posto della nota rimette il suono di NOVA OS.

I nomi degli eventi sono in `src/sounds.rs`: una prova li confronta con il catalogo dei suoni e con l'elenco ricevuto con i file. Quando un evento comincia a essere usato, lì va cambiato da `future` a `used`.

## Permessi

Un interruttore spento nega il permesso, uno acceso lo concede anche per le prossime sessioni. Vale dal prossimo avvio dell'applicazione. Se l'utente non ha ancora scelto, la pagina lo scrive. Alcuni permessi, che il [servizio dei permessi](../services/permessi.md) concede al massimo per una sessione, da qui non si possono accendere.

## Installare applicazioni

![Pagina Applicazioni e permessi: una versione nuova da controllare prima di installarla, con il permesso che aggiunge, e la stessa applicazione installata](../design/prototipo/nova-os-applicazioni.jpg)

*Schermate reali in QEMU, affiancate.*

Un amministratore sceglie un file `.nova` nella finestra di sistema. Prima di chiedere la password la pagina mostra nome, versione, quale sostituisce, editore dichiarato, inizio della firma, grandezza e permessi, con quelli nuovi in evidenza. Un file alterato, una versione precedente o un'applicazione firmata da qualcun altro vengono rifiutati.

I permessi li sceglie chi usa l'applicazione. Le notifiche e la GPU, meno delicate, sono [concesse dall'inizio](../services/permessi.md): la pagina lo dice prima di installare, e ognuno può toglierle. «Rimuovi» chiede una conferma e lascia i documenti e i dati. Chi non è amministratore sceglie solo i propri permessi.

Formato e controlli: [Pacchetti](pacchetti.md). Le scelte sono nella [decisione 0241](../decisions/0241-applicazioni-da-un-file.md).

## Installare senza password

![Impostazioni di NOVA OS: la domanda prima di installare senza password, e RustyStore che aggiorna senza chiederla](../design/prototipo/nova-os-senza-password.jpg)

*Schermate reali in QEMU, affiancate.*

Nella pagina «Account» un amministratore trova «Chiedi la password per installare da RustyStore», acceso all'inizio. Spegnerlo richiede la password una volta: da quel momento [RustyStore](rustystore.md) installa e aggiorna senza chiederla.

- Vale solo per chi lo sceglie. Un utente standard non può installare in nessun caso.
- Per rimuovere un'applicazione, installarne una da un file, gestire gli utenti e aggiornare il sistema la password serve ancora.
- Chi trova aperta la tua sessione può installare applicazioni per tutti: la pagina lo dice prima di confermare. Conviene bloccare lo schermo quando ci si allontana.

I motivi sono nella [decisione 0341](../decisions/0341-installare-senza-password.md).

## Rete

![Pagina Rete delle Impostazioni: un amministratore ha reso privata la rete e bloccato un'applicazione; un altro utente lo vede ma non può cambiarlo](../design/prototipo/nova-os-rete.jpg)

*Schermate reali in QEMU, affiancate. L'applicazione bloccata è di prova.*

Mostra lo stato del collegamento e gli indirizzi, che si aggiornano da soli. Le protezioni sono quelle del [firewall](../network/servizio-di-rete.md#firewall) e valgono per tutti gli utenti:

- una rete è **pubblica** finché un amministratore non la indica come **privata**. Solo in una privata gli altri computer raggiungono le applicazioni che hanno il permesso di riceverli;
- un interruttore **blocca** un'applicazione, subito e anche se ha il permesso di usare la rete;
- le regole più precise, create da un programma, compaiono sotto «Altri blocchi» e si possono togliere.

**Nomi cifrati** nasconde a chi gestisce la rete i nomi dei siti cercati. Si scrivono l'indirizzo del server scelto e il nome del suo certificato, come `9.9.9.9 dns.esempio.it`. All'inizio è spento, e NOVA OS non suggerisce un server: chi lo gestisce vede tutti i nomi. La pagina dice se il server risponde; se non risponde i nomi non si trovano, e nessuno torna in chiaro. Vedere la [decisione 0283](../decisions/0283-nomi-cifrati.md).

Un amministratore riscrive la propria password prima di cambiarle, di nuovo dopo 5 minuti o cambiando pagina. Gli altri le vedono soltanto. Le scelte sono nella [decisione 0152](../decisions/0152-pagina-della-rete.md).

## Wi-Fi

![Il Wi-Fi in NOVA OS: a sinistra la rete accesa dai Controlli rapidi in NOVA Pure, a destra la pagina Wi-Fi in NOVA Deep Blue](../design/prototipo/nova-os-wifi.jpg)

*Schermate reali in QEMU, affiancate. La scheda è simulata, il router è una macchina virtuale con Linux.*

1. La pagina cerca le reti vicine e ne mostra protezione e segnale. Quelle con una protezione superata, o che chiedono un nome utente, non si possono scegliere.
2. «Collega» chiede la password. Se la rete la accetta, si conserva cifrata; altrimenti la pagina dice perché il collegamento non è riuscito.
3. Dopo ogni accesso il computer si collega da solo a una delle reti conservate. «Dimentica» elimina la password.
4. «Rete nascosta» serve per una rete che non mostra il proprio nome.
5. Tra le reti conservate si legge l'[indirizzo](../network/wifi.md#indirizzo-del-computer) con cui il computer si presenta a ognuna, da copiare nel router se ammette solo i computer in un elenco. «Usa l'indirizzo della scheda» lo sostituisce con quello del costruttore, solo per quella rete.

![La pagina Wi-Fi in NOVA Pure: tra le reti conservate, NOVA tre con l'indirizzo della scheda](../design/prototipo/nova-os-wifi-indirizzo.jpg)

*Schermata reale in QEMU, dopo aver scelto l'indirizzo della scheda per la rete «NOVA tre».*

Una rete aperta si può usare dopo un avviso, ma non si conserva. Ogni utente vede solo le proprie reti conservate; un ospite non può scegliere la rete. Come funziona e con quali reti: [Wi-Fi](../network/wifi.md). Le scelte sono nella [decisione 0312](../decisions/0312-reti-wifi-e-password.md).

## VPN

Serve il file di configurazione WireGuard dato dal fornitore della VPN o da chi gestisce la rete. Si sceglie nella finestra di sistema, quindi le Impostazioni ricevono solo quello.

1. La pagina mostra server, indirizzi, che cosa passa dalla VPN e le voci del file che NOVA OS non applica. Mai le chiavi.
2. Un amministratore sceglie il nome e riscrive la propria password. Aggiungere una VPN non la collega.
3. «Collega» inizia il collegamento, uno alla volta. Se il server non risponde il traffico della VPN resta fermo, e la pagina dice come tornare alla rete normale.
4. «Elimina» toglie anche le chiavi, dopo una conferma.

Ogni utente vede solo le proprie. Un ospite non ne ha. Come funziona: [VPN WireGuard](../network/vpn-wireguard.md). Le scelte sono nella [decisione 0217](../decisions/0217-pagina-vpn.md).

## Account

![Pagina Account delle Impostazioni: la password attuale è errata, poi il cambio riesce](../design/prototipo/nova-os-account.jpg)

*Schermate reali in QEMU, affiancate.*

Per cambiare la password servono quella attuale e, due volte, quella nuova. Dopo troppi tentativi errati la pagina dice quanto attendere. La controlla il [servizio delle identità](../services/identita.md), che ne conserva solo un'impronta Argon2id. Chi entra come ospite non ha una password.

![Gestione degli altri utenti: un nuovo utente amministratore, e la domanda prima di eliminarne uno](../design/prototipo/nova-os-utenti.jpg)

*Schermate reali in QEMU, affiancate.*

Un amministratore, riscrivendo la propria password, può creare ed eliminare gli altri utenti, cambiarne il tipo e sostituirne la password. Dopo 5 minuti, o cambiando pagina, va riscritta. Resta sempre almeno un amministratore. Le scelte sono nella [decisione 0150](../decisions/0150-pagina-dell-account.md).

## Diritti

È un'[applicazione del sistema](gestore-delle-applicazioni.md#applicazioni-del-sistema), isolata come le altre. In più riceve:

- l'ingresso alle [preferenze](../services/preferenze.md) dell'utente che la usa;
- un canale verso il gestore delle applicazioni, che accetta solo di valutare e scegliere i permessi, di dire gli indirizzi del computer e di cambiare volume e dispositivi audio;
- un canale verso il servizio dei permessi, che legge le sole regole del firewall e le cambia con il biglietto di un amministratore;
- un canale verso il servizio dell'orologio, che dice se la data è stata regolata e la cambia con il biglietto di un amministratore;
- un ingresso al servizio della VPN, che ne aggiunge una solo con il biglietto di un amministratore e non restituisce mai le chiavi;
- un canale verso i suoni di sistema, che cambia le preferenze e fa ascoltare un suono, ma non segnala eventi;
- il canale della sessione verso il servizio delle identità, con cui cambia la password di chi la usa;
- la cartella `Documenti/Profili`, per i profili di interazione salvati, e nessun altro documento;
- se il disco contiene due versioni, un canale verso il servizio degli aggiornamenti, che ne installa una solo con il biglietto di un amministratore, e uno verso il programma che le cerca in rete;
- un canale verso il servizio dei pacchetti, che installa e rimuove un'applicazione solo con il biglietto di un amministratore;
- un canale verso l'elenco delle schede, che ne autorizza o revoca una solo con il biglietto di un amministratore;
- in sola lettura, le applicazioni installate.

Non può collegarsi alla rete, avviare o fermare un'applicazione, né leggere preferenze e permessi di un altro utente. Per gestire gli altri utenti serve la password di un amministratore, controllata dal servizio delle identità.

## Aggiungere una pagina

| File di `graphics/rusty-settings` | Che cosa aggiungere |
|---|---|
| `src/pages.rs` | La voce di `Page` e il suo contenuto |
| `src/search.rs` | Come trovarla |
| `src/services.rs`, `src/system.rs` | Ciò che chiede al sistema |

Un nuovo servizio va consegnato anche dal gestore, in `give_settings` di `applications/nova-app-manager`.

## Prove

Su Linux: ogni scelta salvata una volta sola, ritorno ai valori iniziali di una sola pagina, colore errato, modifica rifiutata, servizio assente, permessi, suoni, conferma prima di ripristinarli, ricerca, costo della trasparenza, cambio della password, protezioni della rete, permesso scaduto, cavo scollegato a pagina aperta, testo al 200% nella finestra più piccola.

In QEMU, scenario `impostazioni`, con la vera sessione e la vera applicazione, confrontando ogni punto dello schermo con l'immagine attesa:

- `mario`, con il mouse: passa da NOVA Pure a NOVA Deep Blue, sceglie un colore, sposta il dock, prova i profili di sistema Giochi, Creatività e Sviluppo e sceglie Efficienza, concede un permesso e ne nega un altro, crea un utente e ne elimina uno, cerca una pagina, copia un testo e lo incolla nel launcher;
- `anna`, da NOVA Cosmic con la trasparenza accesa: apre le Impostazioni e cambia pagina con la tastiera, porta il dock in basso, sceglie il profilo Prestazioni, sbaglia la password e poi la cambia;
- la scelta Auto di `mario` parte da una misura; i tempi mostrati sono l'unica parte dello schermo che non si confronta;
- dopo lo spegnimento, sul disco ci sono le scelte di ciascuno e, nel registro, i due tentativi di `anna`.

Nello scenario `impostazioni-rete`, con una scheda di rete virtuale:

- `mario` riscrive la password, rende privata la rete e blocca un'applicazione;
- `anna`, utente standard, vede le stesse scelte e prova a cambiarle senza riuscirci;
- sul disco ci sono le regole e, nel registro, le operazioni di `mario`.

Nello scenario `impostazioni-vpn`, con un server WireGuard simulato:

- `mario` sceglie il file, legge il riassunto, riscrive la password, si collega, spegne la VPN dai Controlli rapidi e la elimina;
- `anna`, utente standard, non può aggiungerne e non vede quella di `mario`;
- nel registro ci sono le quattro operazioni, senza nome né server, e tra i segreti non si legge nulla della VPN.

Nello scenario `impostazioni-wifi`, con un router Linux, le prove descritte in [Wi-Fi](../network/wifi.md#prove).

Nello scenario `impostazioni-applicazioni`:

- `mario` sceglie un file con la firma alterata e uno con il contenuto cambiato, che vengono rifiutati, poi installa un'applicazione, la apre dal launcher e la aggiorna mentre è aperta;
- ne rimuove un'altra, che sparisce dal launcher;
- `anna`, utente standard, vede le stesse applicazioni ma non può installarne né rimuoverne.

Nello scenario `impostazioni-aggiornamenti`, su un disco con due versioni:

- `mario` sceglie un file rovinato e uno con la firma alterata, che vengono rifiutati, poi installa la 1.1.0 e riavvia;
- la nuova versione parte, viene confermata e la pagina la mostra in uso;
- `anna`, utente standard, la vede ma non può installarne.

Nello scenario `impostazioni-ricerca`, con un server fuori dalla rete locale:

- `mario` accetta la ricerca giornaliera appena entra, riceve l'avviso della 1.1.0 e da lì apre la pagina;
- riscrive la password e la installa. Il server interrompe la connessione a metà, e lo scaricamento riprende;
- dopo il riavvio la nuova versione è in uso, la scelta è conservata e la domanda non torna.

Nello scenario `impostazioni-schede`, con una scheda di rete e un disco NVMe collegati a computer acceso:

- `mario` apre l'avviso, autorizza sempre la scheda di rete, la toglie e la ricollega: si attiva da sola. Poi la revoca;
- il disco non ha un numero di serie, quindi si autorizza solo per una volta;
- `anna`, utente standard, viene avvisata ma non può decidere;
- alla fine l'elenco delle schede ricordate è vuoto, e il registro dice chi ha deciso che cosa.

Nello scenario `impostazioni-suoni`, con due schede audio virtuali:

- `mario`, con il mouse e la rotellina, porta i suoni di sistema a volume 50, sceglie Completo, spegne un evento e ne ascolta un altro;
- `anna` trova la pagina cercandola con la tastiera, porta tutto il computer a volume 50 e passa all'altra scheda, che non registra ciò che suona. Tornata alla scelta automatica, sceglie Silenzioso e ascolta un suono, che si sente comunque;
- `luca`, con il tocco e il testo al 150%, mette tutto in silenzio, prova ad ascoltare e spegne il computer;
- i due suoni ascoltati escono dalla prima scheda per intero, al volume scelto, poi non esce più nulla: quello ascoltato con l'altra scheda manca. Sul disco restano le scelte di ciascuno.

## Data e ora

![Pagina Data e ora delle Impostazioni: un amministratore ha regolato giorno e ora; per un altro utente ad Auckland è notte e il tema è scuro](../design/prototipo/nova-os-fuso-orario.jpg)

Ogni utente sceglie un luogo tra 46, cercando la città o il Paese. Data e ora della barra, l'aspetto automatico e le date dei file ne seguono subito l'ora. L'ora legale cambia da sola, secondo le regole contenute nel sistema. All'inizio il luogo è Roma.

Un amministratore, riscrivendo la propria password, può regolare la data del computer, che vale per tutti: scrive l'ora del proprio luogo e, se è sbagliato, anche il giorno. Un pulsante torna all'orologio del computer, che non viene mai modificato. Serve anche quando Windows, sullo stesso computer, vi scrive l'ora locale. Come funziona: [Data e ora del computer](../services/orologio.md).

![Pagina Data e ora delle Impostazioni, due volte: una risposta cambiata lungo il percorso non viene usata, poi il server scelto corregge l'ora](../design/prototipo/nova-os-ora-di-rete.jpg)

*Schermate reali in QEMU, affiancate, con server simulati.*

Con **Data e ora dalla rete** un amministratore sceglie uno, due o tre server che tengono l'ora giusta da soli. All'inizio è spenta. Si accettano solo risposte firmate, e la pagina dice perché un'ora non è stata usata: [come funziona](../services/orologio.md#ora-dalla-rete).

Nello scenario `fuso-orario`, con l'orologio del computer alle 9:30 UTC e una correzione di due ore già salvata:

- mario trova le 12:30, torna all'orologio del computer e la barra mostra le 10:30. Poi sceglie il 28 dicembre alle 16:20, e la barra cambia subito;
- mario passa a Tokyo, dove è già il giorno dopo;
- anna trova la data scelta da mario, che non può cambiare, e ritrova Roma. Con l'aspetto automatico passa ad Auckland, dove è notte, e il tema diventa scuro;
- sul disco ognuno ha il proprio luogo, la correzione è quella attesa e il registro indica chi l'ha cambiata.

I due cambi di ora del 2026 in Italia sono provati su Linux.

## Copie di sicurezza

![Pagina Copie di sicurezza delle Impostazioni: la chiave di recupero dopo la scelta del disco, e i documenti ripristinati](../design/prototipo/nova-os-copie.jpg)

*Schermate reali in QEMU, affiancate.*

1. Collega un disco esterno e premi **Usa questo disco**. Ciò che contiene non si elimina. La prima copia parte subito.
2. **Scrivi su carta la chiave di recupero.** Si vede una volta sola, e serve se dimentichi la password o cambi computer.
3. Da allora, quando il disco è collegato, una copia al giorno si fa da sola. **Copia adesso** ne fa un'altra.

**Ripristina** mette i documenti di una copia in `Documenti/Ripristinati`, in una cartella nuova: quelli di adesso non cambiano. **Sfoglia** apre una copia e ripristina un solo file o una sola cartella, sempre lì. **Riapri le copie** usa quelle che un disco contiene già, con la loro chiave di recupero.

Servono dischi ext4, che si preparano da [RustyFiles](rustyfiles.md#dischi-esterni). Come funzionano: [Copie di sicurezza](../storage/copie-di-sicurezza.md). Scelte e motivi: decisioni [0209](../decisions/0209-pagina-delle-copie.md) e [0214](../decisions/0214-un-file-dalle-copie.md).

## Aggiornamenti

![Pagina Aggiornamenti delle Impostazioni: la versione 1.1.0 è pronta per il prossimo riavvio; dopo il riavvio un altro utente la vede in uso](../design/prototipo/nova-os-aggiornamenti.jpg)

*Schermate reali in QEMU, affiancate, prima e dopo il riavvio.*

Mostra la versione in uso, quella pronta per il prossimo riavvio e quella che non si è avviata.

### Dalla rete

![Impostazioni, pagina Aggiornamenti: la versione 1.1.0 trovata in rete, con il pulsante per scaricarla e l'interruttore della ricerca giornaliera](../design/prototipo/nova-os-ricerca-versioni.jpg)

*Domanda, avviso e pagina, schermate reali in QEMU con un server di prova.*

Chi vuole fa cercare le nuove versioni una volta al giorno; la scelta vale solo per lui. «Cerca adesso» funziona anche con la ricerca giornaliera spenta. Della versione trovata si legge quanto è grande. Un amministratore, con la password, la scarica e la installa mentre il computer resta utilizzabile, anche chiudendo le Impostazioni.

Oggi la pagina dice che il computer non sa da dove scaricare: manca il [server pubblico](../boot/versioni-del-sistema.md#ogni-giorno). Le scelte sono nella [decisione 0253](../decisions/0253-domanda-e-avviso-sulle-nuove-versioni.md).

### Da un file

Un amministratore può installarne una da un file `.nova`, anche su una chiavetta. La pagina mostra che cosa il file dichiara, chiede la password e copia la nuova versione accanto a quella in uso, mentre il computer resta utilizzabile. Firma e contenuto li controlla il [servizio degli aggiornamenti](../boot/versioni-del-sistema.md#installazione). Chiudere le Impostazioni o premere «Annulla» interrompe la copia, senza conseguenze.

La nuova versione entra in uso dal riavvio, che sceglie l'utente. Le scelte sono nella [decisione 0218](../decisions/0218-pagina-aggiornamenti.md).

## Schede collegate

![Una scheda di rete collegata a NOVA OS a computer acceso: l'avviso sulla scrivania, e la pagina Schede collegate in cui autorizzarla](../design/prototipo/nova-os-schede.jpg)

*Schermate reali in QEMU, affiancate.*

Una scheda interna collegata a computer acceso [resta ferma](../drivers/autorizzazione-delle-schede.md) finché un amministratore non decide. La scrivania avvisa; qui si legge che cosa la scheda dichiara di essere e si sceglie:

- **Non autorizzare**, già selezionata: resta ferma;
- **Solo questa volta**: si usa finché resta collegata, o finché il computer si spegne;
- **Autorizza sempre**: si riattiva da sola quando si ricollega. Manca se la scheda non ha un numero di serie.

Per autorizzare serve la password. **Revoca** ferma una scheda in uso, dopo aver chiuso i suoi dischi, o dimentica una scheda che non è collegata. Se un disco non finisce di scrivere la pagina lo dice, e si può attendere o fermarlo lo stesso perdendo le ultime modifiche.

Il disco del sistema non si può revocare. Le prese Thunderbolt non sono ancora gestite. Le scelte sono nella [decisione 0219](../decisions/0219-pagina-delle-schede.md).

## Limiti attuali

- Gli indirizzi si vedono ma non si scelgono: li assegna il router. La pagina Wi-Fi funziona solo con la scheda simulata, finché manca il driver di una vera.
- La data non si può leggere dalla rete. Se Windows, sullo stesso computer, sposta l'orologio per l'ora legale, va regolata di nuovo.
- Non tutti i fusi orari sono nell'elenco: per gli altri si sceglie un luogo con la stessa ora.
- Le disposizioni della tastiera sono dodici: mancano, tra le altre, quelle svizzera, portoghese e persiana, e la scrittura di cinese, giapponese e coreano.
- I permessi di un'applicazione aperta cambiano solo al suo prossimo avvio.
