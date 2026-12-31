# NOVA OS

<p align="center">
  <img src="docs/design/references/nova-logo-reference.png" alt="Logo di riferimento di NOVA OS: una N a nastro, azzurra e viola, con orbita e stella" width="420">
</p>

NOVA OS è un sistema operativo desktop originale, scritto principalmente in Rust. Non è una distribuzione Linux: ha un kernel proprio, ibrido e modulare, e affida driver, file, rete, audio e finestre a programmi separati, ciascuno con i soli permessi che gli servono. Si parte da x86-64; ARM64 verrà dopo.

**È in sviluppo e non è ancora utilizzabile ogni giorno.** Oggi si avvia in una macchina virtuale, mostra finestre vere, installa applicazioni firmate ed esegue programmi Linux. Mancano il desktop, le applicazioni per l'utente e il supporto per i computer fisici.

![Due finestre di NOVA OS in QEMU: una finestra Colori e trasparenze davanti a una chiamata Appunti, su uno sfondo di montagne e lago](docs/design/prototipo/nova-os-finestre.jpg)

*Schermata reale di NOVA OS in QEMU, con due programmi di prova.*

**In questa pagina:** [Stato](#stato) · [Avanzamento](#avanzamento) · [Che cosa sa fare oggi](#che-cosa-sa-fare-oggi) · [Direzione visiva](#direzione-visiva) · [Architettura](#architettura) · [Provarlo](#compilare-e-provare) · [Documenti](#documenti-generali) · [Aggiornare il README](#come-si-aggiorna-questa-pagina)

## Stato

Una funzione compare qui solo quando esistono il codice, le prove e un documento che ne descrive i limiti.

### Dove è stato provato

| Ambiente | Che cosa si è provato |
|---|---|
| Linux | Regole e formati dei componenti, con test automatici |
| QEMU, processore emulato | Il sistema, con gli [scenari](docs/development/build-e-test.md#scenari) automatici |
| QEMU, processore reale tramite KVM | I 41 scenari disponibili alla fine della Fase 10 e, in seguito, i [tempi delle finestre](docs/display/verifica-fase-12.md#tempi), su un portatile Intel |
| Computer fisico, senza macchina virtuale | **Mai provato.** Dischi, schede di rete, audio e grafiche sono sempre stati virtuali |

### Avanzamento

<!-- avanzamento: inizio, scritto da `cargo nova progress` -->
**Totale: `████░░░░░░` 42% fatto, 58% da fare.**

Su 367 voci, 8 sono complete, 309 funzionano solo in QEMU e 50 sono da fare.

| Fase | Contenuto | Avanzamento | Complete | Solo QEMU | Da fare | Peso | Stato |
|---|---|---|---:|---:|---:|---:|---|
| 0 | Fondazioni e ambiente di sviluppo | `████████░░` 83% | 5 | 0 | 1 | 1 | conclusa |
| 1 | Primo avvio UEFI in QEMU | `█████░░░░░` 50% | 0 | 2 | 0 | 1 | conclusa |
| 2 | Protocollo di avvio e HAL | `████░░░░░░` 40% | 0 | 4 | 1 | 1 | conclusa |
| 3 | Memoria | `████░░░░░░` 43% | 0 | 7 | 1 | 2 | conclusa |
| 4 | Processori, interrupt e timer | `███░░░░░░░` 37% | 0 | 6 | 2 | 2 | conclusa |
| 5 | Thread, processi e scheduler | `█████░░░░░` 50% | 0 | 8 | 0 | 2 | conclusa |
| 6 | Comunicazione e servizi isolati | `█████░░░░░` 50% | 0 | 3 | 0 | 2 | conclusa |
| 7 | Driver e dispositivi virtuali | `████░░░░░░` 43% | 0 | 28 | 4 | 4 | conclusa |
| 8 | Archiviazione, filesystem e libreria standard | `████░░░░░░` 47% | 0 | 17 | 1 | 3 | conclusa |
| 9 | Servizi di base, identità e sicurezza | `████░░░░░░` 43% | 0 | 7 | 1 | 3 | conclusa |
| 10 | Rete | `███░░░░░░░` 39% | 0 | 19 | 5 | 4 | conclusa |
| 11 | Audio | `████░░░░░░` 43% | 0 | 19 | 3 | 2 | conclusa |
| 12 | Schermo, finestre e input | `███░░░░░░░` 35% | 0 | 5 | 2 | 4 | conclusa |
| 13 | Desktop e applicazioni native | `████░░░░░░` 47% | 0 | 94 | 6 | 8 | in corso |
| 14 | Pacchetti, applicazioni e aggiornamenti | `████░░░░░░` 42% | 0 | 16 | 3 | 3 | conclusa |
| 14B | Compatibilità con Linux | `███░░░░░░░` 39% | 0 | 22 | 6 | 3 | conclusa |
| 15 | Installazione, riparazione e copie di sicurezza | `████░░░░░░` 44% | 0 | 15 | 2 | 3 | in corso |
| 16 | Browser e gestore delle password | `████░░░░░░` 47% | 0 | 20 | 1 | 8 | in corso |
| 17 | AI facoltativa | `███░░░░░░░` 38% | 0 | 7 | 2 | 6 | non iniziata |
| 18 | ARM64 | `████░░░░░░` 40% | 0 | 9 | 2 | 4 | non iniziata |
| 19 | Qualità, sicurezza, distribuzione e supporto | `███░░░░░░░` 31% | 3 | 1 | 7 | 6 | non iniziata |
<!-- avanzamento: fine -->

**Come si legge.** Finito significa utilizzabile su un computer vero. Una voce completa vale uno; una che funziona solo in QEMU vale metà, perché va ancora provata su un computer fisico. Ogni fase conta nel totale secondo il proprio peso. Una fase "conclusa" è stata verificata in QEMU e può avere voci rinviate.

Le percentuali contano le voci dell'[elenco del lavoro](docs/avanzamento.md), con pesi scelti dal progetto: non misurano il tempo che manca. L'elenco cambia a ogni pull request.

## Che cosa sa fare oggi

<!--
Ogni area ha una sezione delimitata da "area" e "fine area". Una pull request modifica solo la propria:
così più lavori in parallelo non si ostacolano. Regole: "Come si aggiorna questa pagina", in fondo.
-->

<!-- area: kernel -->
### Avvio e kernel

<p align="center">
  <img src="docs/design/prototipo/avvio-qemu.png" alt="Schermo di avvio di NOVA OS in QEMU: il simbolo a N al centro di uno sfondo blu quasi nero" width="560">
</p>

*Schermo di avvio reale, in QEMU.*

<p align="center">
  <img src="docs/design/prototipo/nova-os-blocco.jpg" alt="Schermata di NOVA OS dopo un blocco provocato: titolo, istruzioni, ultimi messaggi del kernel e, in arancione, il motivo" width="560">
</p>

*Blocco provocato apposta, in QEMU: il motivo resta sullo schermo.*

- Si avvia da UEFI tramite Limine e mostra il logo appena controlla la memoria.
- Ha anche un caricatore proprio in Rust, ancora in prova e usato solo su richiesta. Se il kernel di una versione è danneggiato, fa partire subito l'altra.
- Se il sistema si blocca, scrive sullo schermo il motivo e gli ultimi messaggi: i computer comuni non hanno una porta da cui leggerli in altro modo.
- Usa più processori e divide il tempo tra i programmi secondo la loro urgenza. Con più CPU, ogni programma riceve la memoria più vicina al processore che lo esegue.
- Distribuisce il lavoro tra i core: prima quelli liberi, i più veloci per ciò che si sta usando, quelli a basso consumo per il lavoro di fondo.
- Nelle Impostazioni si sceglie un profilo: Equilibrato, Prestazioni, che toglie spazio al lavoro di fondo mentre si usa il computer, o Efficienza, che lo limita a un quarto dei processori. Altri tre cambiano come le applicazioni si dividono i processori occupati, senza fermarne nessuna: Giochi dà più tempo a quella in uso, Creatività a quelle che eseguono più lavori insieme, Sviluppo evita che una compilazione rallenti il programma che l'ha avviata. Misurati in QEMU con programmi di prova.
- Ogni programma ha memoria propria e limiti su pagine, thread e tempo. Se si blocca o tenta un accesso vietato, gli altri continuano.
- Riusa per prima la memoria appena restituita: un video non fa più crescere quella occupata dalla macchina virtuale fino al limite.
- Occupa la memoria degli stack solo quando serve, e quella copiata da `fork` solo quando cambia: aprire molti thread o processi costa poco.
- Cambia le zone di memoria grandi un poco alla volta, e dà la precedenza a tastiera e mouse: avviare un motore del browser rallenta molto meno chi sta scrivendo. Misurato in QEMU.
- Avvisa chi gestisce le applicazioni quando la memoria sta finendo, senza che debba controllarla di continuo.
- I programmi comunicano con messaggi e memoria condivisa. Raggiungono solo le risorse che hanno ricevuto.
- Un programma può rinunciare per sempre a file, rete, finestre e altri programmi prima di leggere dati di cui non si fida. La usano i processi con cui [VSCodium](docs/apps/vscodium.md#protezione) mostra l'editor. Provato in QEMU, anche con un programma ostile.
- Legge i programmi caricati all'avvio dove si trovano, senza copiarli: resta più memoria per quelli grandi.
- Applica difese da Meltdown, Spectre e attacchi simili, scelte in base al processore.
- Permette ai programmi le istruzioni AVX e AVX2, che velocizzano video, cifratura e pagine web, solo dove non espongono dati di altri.
- Dopo l'avvio affida tutto a un programma iniziale, che fa partire driver e servizi. Alla chiusura spegne il computer.
- Sui processori che lo permettono, il sistema legge l'ora dal contatore del processore, dopo averlo misurato e continuando a [controllarlo](docs/kernel/interrupt-e-tempo.md#contatore-del-processore): è molto più rapido, e conta per i programmi che disegnano animazioni.
- Dal menu dell'utente si sospende il computer: resta accesa solo la memoria. Al risveglio lo schermo è bloccato e, dopo la password, le applicazioni sono come prima. Provato solo in QEMU, con dischi, rete, audio e schermo simulati.

![Il menu dell'utente di NOVA OS con la voce Sospendi e, dopo il risveglio, lo schermo bloccato che chiede la password](docs/design/prototipo/nova-os-sospensione.jpg)

*Schermate reali in QEMU, affiancate.*

- Lo stesso kernel si avvia anche su **ARM64**, il tipo di processore di molti portatili recenti, in un computer simulato: memoria protetta, quattro processori e programmi isolati funzionano, con le difese dagli attacchi speculativi. Funzionano anche i driver di dischi, rete, USB, tastiera, mouse, schermo e audio, ciascuno limitato alla memoria che gli serve, e il sistema completo si avvia fino al desktop, con impostazioni, file, terminale e rete. Si eseguono anche programmi per Linux ARM64 da riga di comando, come `bash` e `nano` di Ubuntu, senza modificarli. Nessun computer ARM64 vero è stato provato; manca la sospensione. L'installazione, gli aggiornamenti del sistema e l'avvio protetto funzionano su dischi virtuali, con chiavi di prova.

![Il desktop di NOVA OS su un computer ARM64 simulato: il menu dell'utente e una finestra Appunti, su uno sfondo di montagne e lago](docs/design/prototipo/nova-os-arm64.jpg)

*Schermata reale in QEMU, con un processore ARM64 emulato.*

**Limiti:** Limine, scritto in C, è una soluzione temporanea fino a NOVA Boot Manager. Il caricatore in Rust è provato solo con il firmware di QEMU. Alcune varianti degli attacchi speculativi restano possibili. I core di tipo diverso sono provati solo con dati simulati. Il risparmio dei profili è misurato in tempo di processore, non in watt, e nessuno di essi riguarda la scheda grafica o il disco. La sospensione richiede una scheda grafica con un driver proprio, oggi solo quella VirtIO, e nessun disco esterno collegato. Manca Secure Boot.

**Approfondimenti:** [protocollo di avvio](docs/boot/protocollo-di-avvio.md) · [HAL ed eccezioni](docs/kernel/hal.md) · [ARM64](docs/kernel/arm64.md) · [memoria](docs/kernel/memoria.md) · [interrupt e tempo](docs/kernel/interrupt-e-tempo.md) · [processori](docs/kernel/processori.md) · [thread](docs/kernel/thread.md) · [processi](docs/kernel/processi.md) · [handle e messaggi](docs/kernel/messaggi.md) · [esecuzione speculativa](docs/kernel/esecuzione-speculativa.md) · [spegnimento](docs/kernel/alimentazione.md) · [avvio del sistema](docs/services/avvio-del-sistema.md) · [gestore dei servizi](docs/services/gestore-dei-servizi.md)
<!-- fine area: kernel -->

<!-- area: driver -->
### Driver e dispositivi

I driver sono programmi isolati. Un gestore sceglie quello adatto a ogni dispositivo, controlla che risponda e lo riavvia se si interrompe. Con Intel VT-d o AMD-Vi un dispositivo raggiunge soltanto la memoria del proprio driver.

| Dispositivo | Supporto attuale |
|---|---|
| Dischi | VirtIO, NVMe, SATA e chiavette USB, provati con dischi simulati, anche con settori da 4096 byte (NVMe e USB). Il sistema si installa e si avvia anche da un disco SATA. Le chiavette si collegano e si tolgono a computer acceso, anche attraverso concentratori; un errore o un disco lento non fermano la tastiera. Le porte USB funzionano anche nei computer precedenti al 2012 circa, senza controller 3.0 |
| Rete | Schede VirtIO, Intel 82574L e 82576 e Realtek 8139C+, simulate. Le Realtek RTL8111 e 8169, molto diffuse, sono scritte ma non ancora provate: QEMU non le simula. Lo stesso vale per la scheda Wi-Fi Realtek RTL8821CE |
| Audio | Scheda VirtIO e Intel HDA, il tipo presente in quasi tutti i computer, simulata. Cuffie e casse USB: il suono vi passa appena si collegano, e torna al computer quando si tolgono. Provate con un dispositivo simulato |
| Grafica | Scheda VirtIO, con lo schermo preparato dal firmware come riserva |
| Input | Tastiera, mouse, tavoletta e schermo tattile VirtIO; tastiere, mouse e tavolette USB, anche collegati a computer acceso e con i controller USB 1.1 dei computer precedenti al 2009 circa; tastiera e mouse PS/2, il tipo interno dei portatili non recenti. Provati con dispositivi simulati |
| Numeri casuali | Dispositivo VirtIO |

Anche le schede PCI Express si collegano e si tolgono a computer acceso, dove l'alloggiamento lo permette: in una macchina simulata si può aggiungere una scheda audio, una scheda di rete, un disco NVMe o un controller USB. **Una scheda nuova resta ferma, senza driver e senza accesso alla memoria, finché un amministratore non la autorizza con la password**, per una volta o per sempre. L'autorizzazione si può revocare: i dischi in uso si chiudono in sicurezza prima che la scheda si fermi. Un avviso sulla scrivania porta alla pagina «Schede collegate» delle Impostazioni, dove si decide. Le prese Thunderbolt non sono ancora gestite. Un disco aggiunto così si usa come una chiavetta e non può mai prendere il posto di quello del sistema.

A ogni avvio un resoconto locale elenca dispositivi, driver e servizi, senza dati personali. Nessuno lo invia.

![Una scheda di rete collegata a NOVA OS a computer acceso: l'avviso sulla scrivania, e la pagina Schede collegate in cui autorizzarla](docs/design/prototipo/nova-os-schede.jpg)

*Schermate reali in QEMU, affiancate.*

**Limiti:** nessun dispositivo fisico è stato provato. I concentratori USB sono provati solo nella versione 1.1. Il touchpad PS/2 funziona come un mouse, senza gesti con più dita. Mancano altri dispositivi USB, altre schede Wi-Fi, Bluetooth e driver per schede grafiche reali.

**Approfondimenti:** [dispositivi](docs/kernel/dispositivi.md) · [gestore dei dispositivi](docs/drivers/gestore-dei-dispositivi.md) · [autorizzazione delle schede](docs/drivers/autorizzazione-delle-schede.md) · [dischi](docs/drivers/dischi.md) · [schede di rete](docs/drivers/schede-di-rete.md) · [schede audio](docs/drivers/schede-audio.md) · [tastiere, mouse e schermi tattili](docs/drivers/input.md) · [USB](docs/drivers/usb.md) · [schermi](docs/drivers/schermi.md) · [diagnostica locale](docs/services/diagnostica.md)
<!-- fine area: driver -->

<!-- area: file -->
### File e copie di sicurezza

- Legge e scrive partizioni ext4, anche su dischi grandi: in QEMU, copie di sicurezza su un disco USB da 140 GiB preparato da Linux. Gli strumenti ufficiali di Linux controllano i dischi usati nelle prove.
- Legge le chiavette formattate con FAT, exFAT o NTFS, il formato di Windows, appena vengono collegate. Su quelle FAT ed exFAT i programmi del sistema possono anche scrivere, e lo fanno in un ordine che protegge gli altri file se la chiavetta viene tolta a metà. Le esamina un programma separato, così un disco difettoso non ferma il sistema.
- Prepara da capo un disco esterno vuoto o danneggiato: exFAT per scambiare file, ext4 per le copie di sicurezza. Se il disco viene sostituito prima della conferma, non lo tocca.
- Se il servizio che usa il disco si interrompe, riparte da solo e le applicazioni ritrovano i file aperti. Si perde solo ciò che non era ancora salvato.
- Divide un disco esterno in più volumi, per esempio uno per i file e uno per le copie di sicurezza, senza toccare quelli che restano. Lo usano per ora solo le prove.
- Conosce il nome di ogni chiavetta, e si accorge se una viene tolta prima che i file siano al sicuro.
- Il servizio dei file ricorda ciò che ha appena letto e risponde solo a chi chiede: in QEMU i processi di Brave sono pronti in 41 secondi invece di 59. Vale per tutti i programmi.
- Un programma vede solo le cartelle che ha ricevuto, in lettura o anche in scrittura.
- Controlla e ripara da solo un filesystem ext4 danneggiato: ricostruisce le mappe dello spazio libero, recupera le descrizioni perse dalla loro seconda copia e rimette in `lost+found` i file rimasti senza nome. Non elimina mai nulla: se rischia di perdere un file, si ferma e indica quale, dove si trova e quanto se ne legge ancora. Intanto copia su un altro disco tutto ciò che si legge, anche in parte e anche se alcuni settori sono guasti, e lascia un rapporto. Le parti irrecuperabili si eliminano solo dopo aver mostrato che cosa si perde, con una conferma per ogni file. Per i dischi esterni lo fa un programma separato, l'unico che può scrivere direttamente sul disco: se il disco viene tolto a metà si ferma e lo dice, e un recupero interrotto non sembra mai completo. Per ora lo usano solo le prove, manca la finestra. Lo giudica `e2fsck`, lo strumento ufficiale di Linux, su centinaia di danni casuali.
- Un volume ext4 di un disco esterno si allunga nello spazio libero che lo segue, senza spostare i file. Se il disco viene tolto a metà non si perde nulla, e si può ripetere.
- Dopo uno spegnimento improvviso il filesystem resta coerente e conserva tutto ciò che era stato confermato.
- Una volta al giorno, se il disco esterno scelto è collegato, una copia di sicurezza della cartella personale si fa da sola. Se il disco viene tolto a metà, le copie precedenti restano.
- Le copie di sicurezza sono cifrate e si aprono anche con una chiave di recupero da conservare su carta. Una copia dura 90 giorni; l'ultima completa resta sempre.

**Limiti:** il disco è cifrato solo se lo si sceglie durante l'installazione. I dischi NTFS si leggono ma non si modificano. Dalle copie si ripristinano tutti i documenti insieme, non un singolo file.

**Approfondimenti:** [filesystem](docs/storage/filesystem.md) · [servizio dei file](docs/storage/servizio-dei-file.md) · [volumi](docs/storage/volumi.md) · [controllo di ext4](docs/storage/controllo-ext4.md) · [dischi esterni](docs/storage/dischi-esterni.md) · [copie di sicurezza](docs/storage/copie-di-sicurezza.md)
<!-- fine area: file -->

<!-- area: rete -->
### Rete

- Connessioni TCP e messaggi UDP, con IPv4 e IPv6, indirizzo automatico e nomi DNS.
- Un solo servizio usa la scheda. Le applicazioni senza permesso non hanno modo di raggiungere la rete.
- Il firewall blocca per applicazione, indirizzo, porta e tipo di rete, anche a connessione aperta. Nelle reti pubbliche nessuno raggiunge le applicazioni.
- Ricevere connessioni e raggiungere i dispositivi di casa richiedono due permessi distinti.
- I programmi possono cifrare le connessioni con TLS 1.3, tutto in Rust. Un certificato scaduto, falso o di un altro sito viene sempre rifiutato. Uno revocato si riconosce nei siti, negli archivi di applicazioni, nell'ora dalla rete e nei nomi cifrati, se arriva l'elenco di chi lo garantiva.
- Può [cifrare i nomi](docs/network/servizio-di-rete.md#nomi-cifrati) dei siti cercati, con DNS su TLS e il server che un amministratore sceglie. All'inizio è spento. Se il server non risponde, o non dimostra di essere quello scelto, nessun nome esce in chiaro. Provato in QEMU con un server simulato.

![Pagina Rete di NOVA OS, due volte: un server dei nomi con il certificato di un altro non riceve nessun nome, poi quello scelto li traduce](docs/design/prototipo/nova-os-nomi-cifrati.jpg)

*Schermate reali in QEMU, affiancate, con server simulati.*

- Con i nomi cifrati accesi, NOVA Browser [nasconde anche il nome del sito](docs/network/connessioni-cifrate.md#nome-del-sito-nascosto) che ogni connessione direbbe all'inizio. Vale solo per i siti che lo permettono, e l'indirizzo del server resta visibile. Provato in QEMU con siti simulati, cercando il nome in ogni pacchetto uscito.
- Le connessioni con [computer lontani](docs/decisions/0402-connessioni-con-computer-lontani.md) si velocizzano da sole. In una rete simulata, 5 MB da un server a 100 millisecondi arrivano in 1,5 secondi invece di 16. Con siti veri non è ancora misurato.
- Riconosce il cavo scollegato e ricollegato.
- Può far passare il traffico da una [VPN WireGuard](docs/network/vpn-wireguard.md), cifrato da un programma separato. Se la VPN cade la rete si ferma e nessun dato esce in chiaro, nemmeno se un servizio si interrompe. Le chiavi restano cifrate con la password dell'utente, e ogni VPN va confermata da un amministratore. Provato in QEMU con un server simulato.
- La scheda di rete si può collegare e togliere a computer acceso. Se la si ricollega subito, le connessioni aperte riprendono da dove erano.
- Oltre alla scheda virtuale usa due schede Ethernet Intel, 82574L e 82576, finora solo come le simula QEMU.

**In preparazione:** il [Wi-Fi](docs/network/wifi.md). In QEMU NOVA OS trova le reti, si collega con WPA2 o WPA3 a un router Linux, apre connessioni, si ricollega da solo dopo un'interruzione e passa al cavo quando c'è. La rete si sceglie nelle Impostazioni o nei Controlli rapidi, anche se è nascosta. La password resta cifrata sul disco, e dopo l'accesso il computer si collega da solo. Ogni rete vede un indirizzo diverso, così chi ne gestisce più d'una non riconosce il computer; per una singola rete si può scegliere quello della scheda. Con le reti 802.11n riceve i messaggi a gruppi e li rimette in ordine: nella prova il router Linux trasmette a 65 Mbit/s, velocità fissata dalla prova stessa. La scheda è simulata, quindi quella reale [non è ancora misurata](docs/network/wifi.md#prova-di-80211n).

Per un computer vero c'è ora il driver della [Realtek RTL8821CE](docs/network/wifi.md#scheda-realtek), scritto in Rust e **non ancora provato su quella scheda**, che nessuna macchina virtuale simula. Finora ha superato le prove con una scheda simulata, e scrive nei registri gli stessi valori del driver di Linux, tranne che per le parti che non usa. Si ferma a 54 Mbit/s. Dentro la scheda lavora un piccolo programma di Realtek, senza sorgente: non è nel repository, si scarica a parte e se ne controlla l'impronta.

![Il Wi-Fi in NOVA OS: a sinistra la rete accesa dai Controlli rapidi, a destra la pagina con le reti vicine](docs/design/prototipo/nova-os-wifi.jpg)

*Schermate reali in QEMU, affiancate, con una scheda simulata e un router Linux.*

**Limiti:** nessuna scheda di rete è stata provata su un computer vero, e mancano le più comuni. Se il servizio si interrompe riparte da solo, ma le applicazioni già aperte vanno riaperte per usare di nuovo la rete. Mancano multicast e l'interfaccia per le regole del firewall con indirizzi e porte. TLS non è ancora stato provato con siti veri.

**Approfondimenti:** [protocolli](docs/network/protocolli.md) · [servizio di rete](docs/network/servizio-di-rete.md) · [connessioni cifrate](docs/network/connessioni-cifrate.md)
<!-- fine area: rete -->

<!-- area: audio -->
### Audio e suoni di sistema

- Unisce i suoni di più programmi, con volume generale e per programma, bassi, acuti e posizione tra sinistra e destra.
- Registra dal microfono solo con il permesso dell'utente, che si può ritirare durante l'uso.
- Usa le schede Intel HDA, quelle di quasi tutti i computer. Trova da solo altoparlanti, cuffie e microfono; con le cuffie collegate gli altoparlanti tacciono. Se il computer è molto occupato si può sentire una breve pausa, ma il suono non si perde. Finora è provato solo con schede simulate.
- Il suono passa a cuffie e casse USB appena si collegano, senza interrompere chi sta suonando, e torna al computer quando si tolgono.
- Il dispositivo da cui ascoltare o con cui registrare si può anche scegliere, riconoscendolo dal nome. Si sceglie nella pagina Suoni delle Impostazioni.
- Contiene i 40 suoni ufficiali di NOVA OS. NOVA Sound Manager li riproduce ed evita ripetizioni e raffiche. Se esclude un suono del sistema, il registro ne dice il motivo.
- I suoni hanno volumi simili tra loro: avvisi ed errori si sentono un poco di più, quelli dell'interfaccia un poco di meno. I file originali non cambiano.
- Ogni utente ha profilo, volume e suoni sostitutivi propri, conservati tra una sessione e l'altra.
- Hanno un suono l'avvio, lo spegnimento, l'accesso, l'uscita, lo schermo bloccato o sbloccato, la sospensione e il risveglio del computer, la rete persa o ripristinata, un aggiornamento completato o fallito, i dischi USB, le copie di sicurezza e gli errori del sistema. Quelli della sospensione si sentono solo con il profilo Completo.
- Hanno un suono anche il Cestino, le notifiche e un'applicazione interrotta. Quelli di finestre, menu, volume, copie e conferme sono spenti finché l'utente non li accende.
- Nelle Impostazioni si scelgono volume, silenzio e profilo, e ogni evento si può accendere, spegnere e ascoltare.
- Senza il suono di spegnimento, o con il computer in silenzio, NOVA OS si spegne e si riavvia circa 5 secondi prima. Provato in QEMU.

![Pagina Suoni delle Impostazioni: volume, silenzio, profili ed eventi in NOVA Pure, e testo al 150% in NOVA Deep Blue](docs/design/prototipo/nova-os-suoni.jpg)

*Schermate reali in QEMU, affiancate.*

**Limiti:** 7 suoni su 40, di batteria, alimentatore e Bluetooth, aspettano le funzioni a cui appartengono. L'audio è stato ascoltato su un computer vero solo con NOVA OS in una macchina virtuale; le prove automatiche confrontano i campioni prodotti da schede virtuali.

**Approfondimenti:** [servizio audio](docs/audio/servizio-audio.md) · [suoni di sistema](docs/audio/suoni-di-sistema.md)
<!-- fine area: audio -->

<!-- area: finestre -->
### Finestre e input

![Avviso di NOVA OS in alto al centro: «Lettore» sta leggendo lo schermo, sopra due finestre](docs/design/prototipo/nova-os-avviso.jpg)

*Schermata reale in QEMU: quando un'applicazione legge lo schermo, il sistema mostra un avviso che nessuna finestra può coprire.*

- Le finestre si spostano, ridimensionano, ingrandiscono e chiudono con mouse, tocco o sola tastiera.
- Funzionano su più schermi, ciascuno con il proprio ingrandimento, fino al 4K.
- Un programma non vede le finestre degli altri. Per incollare testo copiato altrove o leggere lo schermo serve un permesso.
- Se un driver o il servizio grafico si interrompe, le finestre tornano con il loro contenuto.
- Lo schermo segue la finestra di QEMU quando la si ingrandisce, e i clic arrivano dove si vede la freccia. Provato in QEMU anche su un computer Windows.
- I gesti con tre o più dita li riconosce un servizio a parte: se si ferma, clic, tasti e tocchi continuano e il servizio riparte. Provato in QEMU con uno schermo tattile virtuale; resta da provare con dita vere.
- Due finestre si affiancano con Sistema e una freccia, o trascinandole al bordo dello schermo: un riquadro mostra prima il posto che prenderanno.
- Una finestra si riduce a icona con il suo pulsante o con Sistema+Giù, e torna dov'era dal dock, dal menu Finestre o dalla panoramica.
- I pulsanti delle finestre sono tre sfere di vetro: rossa per chiudere, ambra per ridurre a icona, verde per lo schermo intero. I simboli compaiono passandoci sopra, e restano visibili con il contrasto aumentato, con il lettore dello schermo o dopo un tocco. Ogni utente li sceglie a sinistra o a destra del titolo.

![Pulsanti delle finestre di NOVA OS: sfere rossa, ambra e verde con i simboli al passaggio del puntatore, la rossa premuta, e in NOVA Cosmic a destra del titolo, spente nella finestra non in uso](docs/design/prototipo/nova-os-pulsanti.jpg)

*Schermate reali in QEMU, ritagliate e ingrandite: puntatore su Riduci, pressione su Chiudi e, sotto, i pulsanti a destra in una finestra non in uso e in quella in uso.*

- Le finestre ingrandite lasciano libero lo spazio della barra e del dock; a schermo intero, con il pulsante verde o F11, lo occupano tutto.
- Su un portatile Intel, in QEMU con KVM, comporre un'immagine in Full HD richiede in media da 3 a 6 ms; in 4K, nel caso più pesante, da 12 a 14. Mentre si trascina una finestra in 4K, singole immagini arrivano a 29 ms: la causa è ancora da accertare, ma non è la consegna alla scheda grafica. La misura indica ora quale immagine è lenta e in quale fase.

- Ogni utente sceglie che cosa fanno i gesti, da quattro profili o uno per uno. Il profilo Standard torna sempre con Ctrl+Alt+Esc.
- Lo stesso gesto può fare altro in una sola applicazione. Conta la finestra che le dita toccano.
- Le proprie scelte si salvano con un nome, in un file da copiare su un altro computer. Prima di usare un profilo si legge che cosa cambia.
- La pressione prolungata sul dock e sulla barra ha due gradi, con durata e operazione a scelta. Mentre si preme un anello mostra il tempo, e accanto c'è che cosa succede rilasciando o continuando; spostare il puntatore o Esc annulla.
- Doppio clic, clic centrale e clic destro sul titolo di una finestra possono ingrandirla, ridurla a icona o affiancarla, a scelta. Provato in QEMU.
- La velocità del puntatore va dal 25% al 300%, a scelta di ogni utente e senza accelerazione. Provato in QEMU con un mouse simulato.
- Chi fa clic lentamente o non tiene ferma la mano allunga il tempo del doppio clic e delle pressioni, e allarga il movimento tollerato. La scelta vale subito in ogni applicazione, e si prova nella stessa pagina.

![Pagina «Interazione e gesti» di NOVA OS: elenco dei gesti in NOVA Pure e scelta di un'operazione in NOVA Deep Blue](docs/design/prototipo/nova-os-gesti.jpg)

*Schermate reali in QEMU, affiancate: i gesti di due utenti.*

![Finestre affiancate in NOVA Cosmic: a sinistra il riquadro azzurro che mostra dove andrà la finestra trascinata, a destra le due finestre una accanto all'altra](docs/design/prototipo/nova-os-affiancate.jpg)

*Schermate reali in QEMU, affiancate: una finestra trascinata al bordo destro, prima e dopo averla lasciata.*

**Limiti:** il disegno usa solo il processore. La fluidità su un monitor vero non è stata verificata.

**Approfondimenti:** [finestre](docs/display/finestre.md) · [verifica della Fase 12](docs/display/verifica-fase-12.md) · [gesti e clic](docs/design/NOVA_INTERACTION_ENGINE.md) · [servizio dei gesti](docs/design/NOVA_GESTURE_MANAGER.md) · [impostazioni di interazione](docs/design/NOVA_INTERACTION_SETTINGS.md)
<!-- fine area: finestre -->

<!-- area: desktop -->
### Desktop e componenti

![NOVA OS usato davvero: RustyFiles mostra una cartella appena creata e, dopo lo spegnimento e un nuovo accesso, la stessa cartella con il tema scuro scelto dall'utente](docs/design/prototipo/nova-os-uso.jpg)

*Schermate reali in QEMU, affiancate: `cargo nova desktop` prima e dopo aver spento e riacceso.*

![Tre scrivanie di NOVA OS: in NOVA Pure due finestre, barra in alto e dock in basso; in Cosmic il dock a sinistra; in Deep Blue il menu Finestre aperto, con il testo grande](docs/design/prototipo/nova-os-scrivania.jpg)

*Schermate reali in QEMU, affiancate: la scrivania di tre utenti, ciascuno con il proprio tema. Le due applicazioni nel dock sono di prova.*

- La barra mostra l'elenco delle finestre, l'ora e il menu dell'utente. Il dock avvia le applicazioni e porta davanti quelle aperte.
- Passando il puntatore sul dock le icone crescono, quella indicata più delle vicine, e tornano com'erano quando esce. Chi riduce le animazioni le vede ferme.

![Il dock di NOVA OS in basso e a sinistra: l'icona sotto al puntatore è la più grande, le vicine crescono meno](docs/design/prototipo/nova-os-dock.jpg)

*Schermate reali in QEMU, ritagliate e affiancate.*

- Fermando il puntatore per mezzo secondo su un'applicazione aperta compaiono le anteprime delle sue finestre, anche di quelle ridotte a icona o in un altro desktop. Un clic porta davanti quella scelta, e un pulsante la chiude. Dal dock le apre anche una freccia della tastiera. Chi sta scrivendo può continuare: il pannello non prende la tastiera. In 4K anche sei anteprime grandi compaiono entro il tempo di un'immagine, misurato su un computer fisico con il servizio grafico eseguito in Linux: 11,7 ms di solito, 13,5 al massimo.

![Le anteprime accanto al dock: in NOVA Pure sopra l'icona, in NOVA Cosmic alla sua destra con la finestra di un altro desktop](docs/design/prototipo/nova-os-anteprime.jpg)

*Schermate dello scenario `anteprime`, ritagliate e affiancate: in QEMU ogni punto è uguale.*

- Il dock ha tre parti: le applicazioni preferite, ciò che è aperto e il Cestino. Le preferite restano anche da chiuse: all'inizio browser, file, store, terminale e impostazioni, poi quelle che si scelgono. La prima icona apre l'elenco di tutte le applicazioni installate, con la ricerca.
- Le finestre ridotte a icona restano nel dock in miniatura, con il loro vero contenuto. Un clic le riporta, anche da un altro desktop.
- L'icona del Cestino mostra se contiene qualcosa. Un clic lo apre in RustyFiles.

![Il dock di NOVA OS in tre parti: in NOVA Pure in basso, con l'elenco delle applicazioni aperto; in NOVA Deep Blue a sinistra, con una finestra ridotta a icona](docs/design/prototipo/nova-os-dock-tre-parti.jpg)

*Schermate dello scenario `dock`, ritagliate e affiancate: in QEMU ogni punto è uguale.*

- Le applicazioni si trascinano nel dock dall'elenco o dal launcher, si riordinano e si tolgono trascinandole fuori, con mouse o dita. Esc annulla.

![Un'applicazione trascinata sul dock, che le fa posto; una trascinata fuori, con la scritta «Togli dal dock»; Impostazioni trascinata nel dock di lato](docs/design/prototipo/nova-os-dock-trascinare.jpg)

*Schermate dello scenario `dock`, ritagliate e affiancate: in QEMU ogni punto è uguale.*

- Si trascina anche dalle finestre: un'applicazione da RustyStore al dock, una cartella da RustyFiles accanto al Cestino, un documento sul Cestino. Finché non si lascia l'icona, nessun altro programma sa che cosa si sta spostando.

![In NOVA Pure una cartella trascinata da RustyFiles nel dock, che le fa posto accanto al Cestino; in NOVA Deep Blue una cartella trascinata con un dito sul Cestino, con la scritta «Sposta nel Cestino»](docs/design/prototipo/nova-os-dock-dalle-finestre.jpg)

*Schermate reali in QEMU, affiancate.*

- A schermo intero barra e dock spariscono. Tornano quando il puntatore si ferma mezzo secondo sul loro bordo, con un tocco o con la tastiera, e si nascondono di nuovo quando ci si allontana. La finestra non si sposta mai, quindi i clic arrivano sempre dove si preme.

![Una finestra di NOVA OS a schermo intero: senza barra né dock; con il dock richiamato dal bordo; con barra e pulsanti; e in NOVA Deep Blue con il dock di lato richiamato da un dito](docs/design/prototipo/nova-os-schermo-intero.jpg)

*Schermate dello scenario `schermo-intero`, affiancate: in QEMU ogni punto è uguale.*

- La ricerca si apre sopra a ogni finestra con Sistema+F, con Sistema+Spazio o con la lente nella barra. In una finestra di Windows, che tiene per sé Windows+F e Windows+Spazio, si usa Ctrl+Alt+R. Trova applicazioni, singole impostazioni e comandi come «blocca lo schermo» o «spegni», che chiede conferma. Si usa senza lasciare la tastiera.

![La ricerca di NOVA OS: in NOVA Pure applicazioni, impostazioni e comandi per «ri», e in NOVA Deep Blue, con il testo grande, un comando scelto con le frecce](docs/design/prototipo/nova-os-ricerca.jpg)

*Schermate reali in QEMU, affiancate: la ricerca di due utenti. Due applicazioni sono di prova.*

- La stessa ricerca trova per nome file e cartelle dei Documenti, senza creare un indice. Apre le immagini in RustyPhotos e mostra gli altri file in RustyFiles, scelti nella loro cartella. Il contenuto dei file e i dischi esterni restano esclusi.

![La ricerca di NOVA OS trova il documento «orari.txt», scelto con le frecce, e Invio lo mostra in RustyFiles, scelto nella sua cartella e con l'anteprima](docs/design/prototipo/nova-os-ricerca-documenti.jpg)

*Schermate dello scenario `ricerca-documenti`, affiancate: in QEMU ogni punto è uguale.*

- Il launcher si apre dalla barra o con Maiusc+Sistema+Spazio. Cerca le applicazioni e le singole impostazioni, tiene quelle preferite nel dock e ricorda le recenti. La ricerca resta nel computer.
- All'accensione si crea il primo utente o si accede con nome e password. Lo schermo si blocca con Sistema+L, dal menu o da solo dopo dieci minuti senza usare il computer, che si possono cambiare: le applicazioni continuano a lavorare, ma niente di ciò che mostrano si vede finché non si scrive la password.
- Accesso e blocco sono un programma separato dalla sessione. Se si interrompe, o se si interrompe il servizio grafico, lo schermo resta bloccato.
- Da menu si esce, si riavvia e si spegne. Prima si chiede alle applicazioni aperte di chiudersi, così il lavoro non salvato non si perde senza avviso.
- Se nessuno usa il computer lo schermo si spegne, dopo il tempo che si sceglie nelle Impostazioni. Il primo tasto o movimento lo riaccende e non fa altro, così non si preme nulla alla cieca.
- Barra, dock e menu si usano con mouse, tocco o sola tastiera.
- I Controlli rapidi mostrano lo stato vero della rete e cambiano il volume del computer, che si trova anche nelle Impostazioni. Ciò che manca risulta non disponibile. Si usano anche con la sola tastiera, dalla prima riga.
- Una VPN si aggiunge dalle Impostazioni con il file del fornitore, dopo aver letto che cosa farà, e si accende dai Controlli rapidi. Aggiungerla non la collega.
- Le applicazioni con il permesso inviano notifiche, che compaiono nell'angolo senza interrompere chi scrive. Si possono silenziare una per una o tutte. Non restano sul disco.
- I desktop virtuali separano i lavori: se ne apre uno nuovo quando serve, da tasti, gesti o menu, e quelli vuoti si chiudono da soli.
- La panoramica mostra insieme tutte le finestre. Le anteprime le disegna il servizio grafico: la scrivania non può leggere il contenuto delle applicazioni.
- Finestre, menu e notifiche compaiono e si chiudono con una breve animazione, anche passando da un desktop all'altro. Nelle Impostazioni si può ridurre o spegnere.
- La scrivania è un programma separato: se si interrompe, le finestre restano aperte e la scrivania riparte da sola.

- Con Edit Mode il dock si sposta, si ridimensiona e si riordina vedendo subito il risultato, con mouse, tocco o tastiera. Le applicazioni si trascinano al loro posto. Senza conferma torna com'era.
- Si nascondono anche parti della barra, del launcher e dei Controlli rapidi, per esempio la data o le applicazioni recenti, e si cambia il loro ordine.
- La barra può stare in alto o in basso. In basso il dock le sta sopra e i menu si aprono verso l'alto.

![NOVA OS con la barra in basso: il dock le sta sopra e il launcher si apre verso l'alto](docs/design/prototipo/nova-os-barra-in-basso.jpg)

*La barra in basso, in QEMU.*

![Le VPN in NOVA OS: a sinistra il riassunto di un file prima di aggiungerlo, a destra la VPN accesa dai Controlli rapidi](docs/design/prototipo/nova-os-vpn.jpg)

*Schermate reali in QEMU, affiancate: una VPN da aggiungere e la stessa accesa dai Controlli rapidi.*

![Edit Mode di NOVA OS: dock spostato a sinistra in NOVA Pure e ingrandito in NOVA Deep Blue, con il pannello delle modifiche](docs/design/prototipo/nova-os-disposizione.jpg)

*Schermate reali in QEMU, affiancate: due utenti modificano il proprio dock.*

![Desktop virtuali in NOVA OS: in NOVA Pure il primo di due, con una finestra, e in NOVA Deep Blue il secondo, ancora vuoto; la barra indica quello in uso](docs/design/prototipo/nova-os-desktop.jpg)

*Schermate reali in QEMU, affiancate: i desktop virtuali di due utenti.*

![Panoramica delle finestre in NOVA Deep Blue, con due anteprime, e menu Finestre in NOVA Pure con l'elenco di finestre e desktop](docs/design/prototipo/nova-os-panoramica.jpg)

*Schermate reali in QEMU, affiancate: la panoramica e il menu che la apre.*

![Accesso a NOVA OS: a sinistra la creazione del primo utente, a destra lo schermo bloccato, con il solo nome dell'utente e il campo della password](docs/design/prototipo/nova-os-accesso.jpg)

*Schermate reali in QEMU, affiancate: il primo avvio e lo schermo bloccato.*

![Il launcher di NOVA OS in NOVA Pure, con applicazioni preferite e recenti, e in NOVA Deep Blue, con il testo grande](docs/design/prototipo/nova-os-launcher.jpg)

*Schermate reali in QEMU, affiancate: il launcher di due utenti.*

![Il launcher di NOVA OS trova l'impostazione «Fuso orario», e sceglierla apre le Impostazioni sulla pagina Data e ora](docs/design/prototipo/nova-os-cerca-impostazioni.jpg)

*Schermate reali in QEMU, affiancate.*

![Notifiche in NOVA OS: l'avviso di un'applicazione in NOVA Pure e quello di un'applicazione che si è interrotta in NOVA Deep Blue](docs/design/prototipo/nova-os-notifiche.jpg)

*Schermate reali in QEMU, affiancate: la notifica di un'applicazione e quella del sistema.*

![Notifica «La memoria è quasi piena» sopra cinque finestre di RustyShot](docs/design/prototipo/nova-os-memoria.jpg)

*Schermata reale in QEMU: la memoria sta per finire. Premendo la notifica si apre RustyMonitor, che mostra anche lo stato della memoria.*

![Controlli rapidi di NOVA OS: volume in NOVA Pure con il cavo di rete scollegato, e audio silenzioso in NOVA Deep Blue](docs/design/prototipo/nova-os-controlli.jpg)

*Schermate reali in QEMU, affiancate: i Controlli rapidi di due utenti.*

![Elenco della spesa in tre finestre di NOVA OS: menu aperto in NOVA Pure, domanda di conferma in Cosmic, elenco in Deep Blue](docs/design/prototipo/nova-os-componenti.jpg)

*Schermate reali in QEMU, affiancate: la stessa applicazione di prova nei tre temi.*

- Le applicazioni dispongono di pulsanti, menu, campi, elenchi, interruttori, cursori e domande di conferma.
- In ogni campo il testo si seleziona, copia, taglia e incolla, anche tra applicazioni diverse. Un'applicazione legge gli appunti solo quando è l'utente a incollare, o con il suo permesso.
- Ctrl+Z annulla ciò che si è scritto, cancellato o incollato in un campo, e Ctrl+Y lo ripete. Nelle password non vale, per non conservare ciò che si è cancellato.
- Ogni componente si usa con mouse, tastiera e tocco, nei tre temi, con testo fino al 200%.
- Il lettore dello schermo segue il componente in uso e ne dice nome, ruolo e stato, anche a schermo bloccato e senza mai leggere una password. Parla in italiano con una voce naturale, o con una più semplice se il computer non è abbastanza potente, e Ctrl+Sistema+Invio lo accende anche prima dell'accesso. In QEMU le frasi escono intere da una scheda audio virtuale, e la voce naturale è stata ascoltata e approvata da una macchina virtuale su Windows. Con NOVA OS avviato direttamente su un computer fisico non è ancora stata provata. Con KVM comincia a parlare in meno di 300 millisecondi. Mentre parla, i suoni di sistema si abbassano.

![La stessa scrivania di NOVA OS prima e dopo il cambio di tema: due finestre chiare in NOVA Pure, le stesse due scure in NOVA Deep Blue](docs/design/prototipo/nova-os-preferenze.jpg)

*Schermate reali in QEMU, affiancate: una sola scelta dell'utente cambia applicazioni, cornici e sfondo.*

![Le Impostazioni di NOVA OS: pagina Aspetto in NOVA Pure e permessi di un'applicazione in NOVA Deep Blue, con il dock a sinistra](docs/design/prototipo/nova-os-impostazioni.jpg)

*Schermate reali in QEMU, affiancate: RustySettings, prima e dopo aver cambiato tema e posizione del dock.*

![Le Impostazioni di NOVA OS in NOVA Cosmic con la trasparenza: dietro a finestra, barra e dock si intravede lo sfondo sfocato](docs/design/prototipo/nova-os-trasparenza.jpg)

*Schermata reale in QEMU: la trasparenza accesa.*

![Pagina Applicazioni e permessi: una versione nuova da controllare prima di installarla, con il permesso che aggiunge, e la stessa applicazione installata](docs/design/prototipo/nova-os-applicazioni.jpg)

*Schermate reali in QEMU, affiancate: un'applicazione aggiornata da un file.*

![RustyFiles in NOVA OS: una lettera con la sua anteprima in NOVA Pure, e una cartella nuova in NOVA Deep Blue con il testo grande](docs/design/prototipo/nova-os-rustyfiles.jpg)

*Schermate reali in QEMU, affiancate: RustyFiles con i documenti di due utenti.*

![RustyFiles in NOVA OS: una lettera spostata sulla chiavetta «LE MIE FOTO», e la domanda prima di eliminare un file che lì non ha un Cestino](docs/design/prototipo/nova-os-chiavetta.jpg)

*Schermate reali in QEMU, affiancate: la stessa finestra su una chiavetta USB.*

![RustyFiles in NOVA OS: una cartella compressa in un archivio ZIP, con il suo contenuto, e la stessa cartella estratta](docs/design/prototipo/nova-os-archivi.jpg)

*Schermate reali in QEMU, affiancate: un archivio ZIP creato e poi estratto.*

![RustyFiles in NOVA OS: una lettera trascinata su una cartella e l'elenco dopo lo spostamento](docs/design/prototipo/nova-os-trascinare.jpg)

*Schermate reali in QEMU, affiancate.*

- RustyFiles apre documenti e chiavette in più schede, cerca per nome e mostra l'inizio dei file di testo e l'anteprima delle immagini JPEG e PNG. Nell'elenco ogni fotografia ha la sua miniatura. Una foto enorme o danneggiata non blocca la finestra.
- Una copia compare solo quando è completa e confrontata con l'originale. Se il computer si spegne a metà, l'originale resta intatto. Nessun file viene sostituito.
- Ciò che si elimina va nel Cestino e si può ripristinare. Solo l'eliminazione definitiva chiede conferma. Quasi ogni azione si può annullare.
- Una cartella diventa un archivio ZIP con un pulsante, e un archivio mostra il proprio contenuto prima di essere estratto. Quelli danneggiati, o con nomi che porterebbero un file altrove, si rifiutano interi.
- I file si trascinano con il mouse o con un dito su una cartella, una chiavetta o il Cestino, e accanto al puntatore si legge che cosa succederà.
- Sulle chiavette si copia e si sposta allo stesso modo. Dopo ogni azione RustyFiles salva tutto e dice che il disco si può togliere, senza doverlo espellere.
- Un disco vuoto o danneggiato si prepara da RustyFiles, dopo una conferma che dice quale disco si cancella. Nella stessa finestra gli si può dare un nome.

![RustyDisks in NOVA OS: la domanda su una parte irrecuperabile di un file in NOVA Pure, con «Non eliminare» già scelto, e l'esito della riparazione con testo grande in NOVA Deep Blue](docs/design/prototipo/nova-os-dischi.jpg)

*Schermate reali in QEMU, affiancate, con un disco danneggiato apposta.*

- RustyDisks controlla un disco esterno ext4, ne copia altrove i file che si leggono e lo corregge. Una parte irrecuperabile si elimina solo dopo aver visto dove si trova e che cosa resterebbe, con una conferma ogni volta. Allunga anche un volume integro nello spazio libero che lo segue, e divide un disco in più volumi, ognuno con un nome se serve: prima di eliminarne uno mostra che cosa contiene. Mai provato su un disco fisico.

![Un disco diviso in volumi con RustyDisks in NOVA OS: la scelta di formato, dimensione e nome, e il volume «viaggi 26» subito presente anche in RustyFiles](docs/design/prototipo/nova-os-volumi.jpg)

*Schermate reali in QEMU, affiancate, con dischi virtuali.*

![RustyPhotos in NOVA OS: una fotografia aperta da RustyFiles in NOVA Pure, e un'immagine con testo grande in NOVA Deep Blue](docs/design/prototipo/nova-os-immagini.jpg)

*Schermate reali in QEMU, affiancate.*

- RustyPhotos apre le immagini JPEG e PNG da RustyFiles o dal menu, le ingrandisce, anche con due dita, le ruota e passa alle altre della stessa cartella. Vede solo quella cartella e non può cambiare nulla.

![RustyStore in NOVA OS: le applicazioni di un archivio con un aggiornamento, e una da installare con ciò che le serve](docs/design/prototipo/nova-os-rustystore.jpg)

*Schermate reali in QEMU, affiancate.*

- RustyStore cerca, installa e aggiorna le applicazioni degli archivi che aggiungi con indirizzo e chiave. Ne installa fino a quattro insieme e mette le altre in fila. Ogni installazione chiede la password di un amministratore, che può [toglierla per sé](docs/apps/impostazioni.md#installare-senza-password) nelle Impostazioni. La connessione può essere cifrata, e ciò che arriva è sempre firmato. Un archivio di NOVA OS non c'è ancora.

![Impostazioni di NOVA OS: la domanda prima di installare senza password, e RustyStore che aggiorna senza chiederla](docs/design/prototipo/nova-os-senza-password.jpg)

*Schermate reali in QEMU, affiancate.*

- Con `cargo nova desktop`, RustyStore offre WordCraft e Claude Code [preparati sul proprio computer](docs/apps/rustystore.md#applicazioni-preparate-su-questo-computer), senza passare dalla rete. Restano disponibili anche se il sistema si apre da un'altra copia del repository, e un archivio vuoto o che non risponde lo dice.

![RustyStore in NOVA OS: WordCraft e Claude Code nell'archivio di questo computer, e la pagina di Claude Code prima di installarlo](docs/design/prototipo/nova-os-archivio-locale.jpg)

*Schermate reali in QEMU, affiancate.*

![RustyMonitor in NOVA OS: processore e memoria di ogni applicazione, e la domanda prima di fermarne una](docs/design/prototipo/nova-os-monitor.jpg)

*Schermate reali in QEMU, affiancate: RustyMonitor con le applicazioni di un utente.*

- RustyMonitor mostra quanto lavorano processore e memoria, in tutto e per ogni applicazione, e ne ferma una che non risponde dopo una conferma. Non riceve privilegi: conosce solo le applicazioni della sessione in corso.

![RustyShot in NOVA OS: l'anteprima dello schermo con un menu aperto in NOVA Pure, e un'immagine ancora da salvare in NOVA Deep Blue](docs/design/prototipo/nova-os-schermata.jpg)

*Schermate reali in QEMU, affiancate.*

- Il tasto Stamp apre RustyShot: mostra un'immagine dello schermo, menu aperti compresi, e la salva in PNG solo se lo si chiede, intera o solo nella parte scelta. Vede soltanto la cartella Immagini; per salvare altrove è il sistema a chiedere dove, e RustyShot non vede le altre cartelle. In QEMU il file riletto dal disco coincide con lo schermo.
- Le applicazioni occupano la memoria solo quando serve: in QEMU con 1 GB se ne tengono aperte molte insieme. Se non ce n'è più, la scrivania lo dice invece di aprirne una che si interromperebbe.

![RustyTerminal in NOVA OS: bash di Ubuntu con testo colorato e una cornice in NOVA Pure, e un programma finito con un errore in NOVA Deep Blue](docs/design/prototipo/nova-os-terminale.jpg)

*Schermate reali in QEMU, affiancate: la shell di Ubuntu in RustyTerminal.*

- RustyTerminal apre le applicazioni per Linux da riga di comando, con colori, cronologia, copia e incolla con Ctrl+C e Ctrl+V o con il tasto destro. Ogni finestra ha solo i permessi della propria applicazione.

![RustyTerminal in NOVA OS con la shell del sistema: a sinistra file copiati, spostati, eliminati ed elencati, e una pausa fermata con Ctrl+C; a destra, in NOVA Deep Blue, le modifiche rifiutate senza il permesso](docs/design/prototipo/nova-os-shell.jpg)

*Schermate reali in QEMU, affiancate: la shell di NOVA OS.*

- Aperto in una finestra di Windows, NOVA OS ha gli appunti [in comune](docs/development/build-e-test.md#copiare-e-incollare-con-windows): un testo copiato o tagliato da una parte si incolla dall'altra. Le password di RustyVault non escono.

![RustyTerminal in NOVA OS, con due comandi incollati da un altro computer e i loro risultati](docs/design/prototipo/nova-os-appunti-condivisi.jpg)

*Schermata reale in QEMU: i due comandi `echo` arrivano dagli appunti di un altro computer, simulato dalla prova.*

- Sistema+V apre la [cronologia degli appunti](docs/apps/scrivania.md#cronologia-degli-appunti): i testi copiati o tagliati dopo l'accesso, da incollare di nuovo. Le password di RustyVault non compaiono, e l'elenco si svuota quando si esce o si spegne. In una finestra di Windows si usa Ctrl+Alt+V.

![Cronologia degli appunti in NOVA OS: due testi copiati dal terminale](docs/design/prototipo/nova-os-cronologia-appunti.jpg)

*Schermata reale in QEMU: la cronologia sopra a RustyTerminal.*

- RustyTerminal si apre anche da solo, con la [shell di NOVA OS](docs/apps/shell.md): brush, compatibile con bash e scritta in Rust. La riga si corregge in ogni punto, la cronologia resta dopo aver chiuso, Tab completa i nomi e Ctrl+C ferma programmi e cicli. Vede i documenti solo se l'utente lo concede, e per modificarli serve un secondo permesso. Non riceve la rete. Quattordici [comandi](docs/apps/shell.md#comandi), scritti per NOVA OS, elencano, copiano, spostano ed eliminano i file: un file copiato ha il suo nome solo quando è completo. Il nome di un'applicazione installata [la apre](docs/apps/shell.md#applicazioni) come dal dock, con le stesse domande sui permessi. I programmi per Linux da riga di comando, come git e Python, si installano nella propria finestra: dichiarano quanta memoria possono usare, e hanno la rete solo se l'utente la concede. In QEMU otto script danno gli stessi risultati di bash.

![Applicazioni aperte dalla shell di NOVA OS: a sinistra il nome «appunti» ne apre la finestra; a destra «ricette» fa comparire la domanda sulla rete](docs/design/prototipo/nova-os-applicazioni-dalla-shell.jpg)

*Schermate reali in QEMU, affiancate. Le applicazioni sono di prova.*

![NOVA OS chiede i permessi prima di avviare un'applicazione: la rete in NOVA Pure, il microfono in NOVA Deep Blue con testo ingrandito](docs/design/prototipo/nova-os-permessi.jpg)

*Schermate reali in QEMU, affiancate. L'applicazione è di prova.*

- Prima del primo avvio il sistema chiede che cosa può usare un'applicazione, un permesso per volta e con il motivo. Si può rifiutare, concedere fino all'uscita o per sempre. Chi preme Invio senza leggere non concede nulla.

![Pagina Tastiera delle Impostazioni di NOVA OS: una combinazione già in uso in NOVA Pure, e l'elenco delle scorciatoie in NOVA Deep Blue](docs/design/prototipo/nova-os-tastiera.jpg)

*Schermate reali in QEMU, affiancate.*

- Ognuno sceglie le proprie scorciatoie da tastiera, o ne toglie una. Una combinazione già in uso non si perde per errore: le Impostazioni dicono chi la usa.
- La tastiera è italiana, americana, britannica, francese, spagnola, tedesca, polacca, greca, russa, ucraina, ebraica o araba, a scelta di ogni utente, con gli accenti che si scrivono in due tasti. Ebraico e arabo si scrivono da destra a sinistra, e cursore e selezione li seguono. Con un altro alfabeto una scorciatoia, o un pulsante nella barra, passa alle lettere latine e torna indietro. La schermata di accesso mostra quella in uso e permette di cambiarla, perché una password non si vede mentre si scrive.

![Pagina Tastiera di NOVA OS, due volte: con la tastiera ebraica e con quella araba una parola comincia dal bordo destro del campo di ricerca, e il cursore è alla sua sinistra](docs/design/prototipo/nova-os-ebraico-arabo.jpg)

*Schermata reale in QEMU.*

![Pagina Data e ora delle Impostazioni di NOVA OS: un amministratore ha regolato giorno e ora, ad Auckland è notte e il tema è scuro](docs/design/prototipo/nova-os-fuso-orario.jpg)

*Schermate reali in QEMU, affiancate.*

- La barra mostra data e ora. Ognuno sceglie il proprio fuso orario tra 46 luoghi: l'orologio, il passaggio tra chiaro e scuro e le date dei file lo seguono subito, e l'ora legale cambia da sola.
- Un amministratore può regolare data e ora per tutti, senza modificare l'orologio del computer, che resta giusto per un altro sistema installato.

![Pagina Data e ora di NOVA OS, due volte: una risposta cambiata lungo il percorso non viene usata, poi il server scelto dall'amministratore corregge l'ora](docs/design/prototipo/nova-os-ora-di-rete.jpg)

*Schermate reali in QEMU, affiancate, con server simulati.*

- Un amministratore può [far tenere l'ora giusta alla rete](docs/services/orologio.md#ora-dalla-rete). All'inizio è spenta e nessun server viene contattato. Si accettano solo risposte firmate: chi controlla la rete non può cambiare la data, e un salto di oltre un giorno viene rifiutato. Non è ancora provata con un server vero.

![Finestra «Scegli un file» di NOVA OS sopra le Impostazioni, con un suono scelto dai documenti, e la stessa finestra in NOVA Deep Blue durante una ricerca](docs/design/prototipo/nova-os-scelta-file.jpg)

*Schermate reali in QEMU, affiancate.*

- Quando un'applicazione ha bisogno di un file, è il sistema a mostrare i documenti: l'applicazione riceve una copia di quello scelto e non vede gli altri. Così si usa un proprio suono al posto di uno di NOVA OS.

- RustySettings è la prima applicazione del sistema: cambia aspetto e dock, e mostra per ogni applicazione i permessi chiesti e il motivo.
- Tema, colore, contrasto, dimensione del testo e movimento si scelgono una volta e valgono per ogni finestra. L'aspetto può seguire l'ora.

![Impostazioni di NOVA OS con tutto ingrandito: al 125% in NOVA Pure e al massimo in NOVA Deep Blue, dove anche il testo è più grande](docs/design/prototipo/nova-os-ingrandimento.jpg)

*Schermate reali in QEMU, affiancate, sullo stesso schermo.*

- La pagina Schermi ed energia mostra risoluzione, frequenza e ingrandimento di ogni schermo collegato, e quando si spegne da solo.
- Chi vede poco ingrandisce tutto insieme: testo, icone, finestre, barra e dock. Le finestre aperte restano al loro posto e per intero.
- Finestre, barra e dock possono lasciar intravedere lo sfondo sfocato. Per impostazione predefinita il sistema misura quanto costa e la accende solo se il computer è abbastanza veloce; le Impostazioni mostrano la differenza in millisecondi.
![Pagina Account delle Impostazioni di NOVA OS: la password attuale è errata, poi il cambio riesce](docs/design/prototipo/nova-os-account.jpg)

*Schermate reali in QEMU, affiancate: il cambio della password.*

- Dalle Impostazioni ognuno cambia la propria password, dopo aver scritto quella attuale. Troppi tentativi errati impongono un'attesa.
- Un amministratore, riscrivendo la propria password, crea ed elimina gli altri utenti, ne cambia il tipo e ne sostituisce la password.

![Gestione degli altri utenti in NOVA OS: un nuovo utente amministratore, e la domanda prima di eliminarne uno](docs/design/prototipo/nova-os-utenti.jpg)

*Schermate reali in QEMU, affiancate: RustySettings usata da un amministratore.*

- La pagina Rete mostra gli indirizzi del computer. Un amministratore vi sceglie se fidarsi della rete in uso e quali applicazioni bloccare, per tutti gli utenti.

![Pagina Rete delle Impostazioni di NOVA OS: un amministratore ha bloccato un'applicazione, un altro utente lo vede ma non può cambiarlo](docs/design/prototipo/nova-os-rete.jpg)

*Schermate reali in QEMU, affiancate: a sinistra un amministratore, a destra un utente standard.*

![Pagina Copie di sicurezza delle Impostazioni di NOVA OS: la chiave di recupero da scrivere dopo la scelta del disco, e i documenti di una copia ripristinati](docs/design/prototipo/nova-os-copie.jpg)

*Schermate reali in QEMU, affiancate.*

- Per le copie di sicurezza si sceglie un disco esterno e si scrive su carta la chiave di recupero. Da allora si fanno da sole, e i documenti di una copia si ripristinano in una cartella nuova, senza toccare quelli di adesso. Si può anche sfogliare una copia e recuperare un solo file.

- Ogni utente ritrova le proprie scelte dopo il riavvio. Un file rovinato o uno spegnimento improvviso non impediscono l'accesso.

- Il 28 dicembre 2026 i 138 [scenari](docs/development/build-e-test.md#scenari) automatici sono stati ripetuti tutti in QEMU con il desktop completo, e ognuno è riuscito. Due solo dopo un rimedio alla prova o all'ambiente. `rete` ha superato una volta il tempo massimo e poi è riuscito 32 volte di seguito: la causa di quell'attesa non è ancora nota.

**Limiti:** degli schermi le Impostazioni non cambiano risoluzione e frequenza. La scrivania si usa in QEMU e non è ancora provata su un computer vero. Le icone delle applicazioni installate sono generiche. RustyFiles non modifica i dischi NTFS e non apre ancora i file con altre applicazioni. Luminosità, Bluetooth e batteria non sono ancora disponibili. Con il tocco non si seleziona il testo di un campo. La voce del lettore dello schermo non è ancora stata provata da chi ne ha bisogno. Il tocco è provato solo con uno schermo tattile virtuale.

**Approfondimenti:** [scrivania](docs/apps/scrivania.md) · [impostazioni](docs/apps/impostazioni.md) · [RustyFiles](docs/apps/rustyfiles.md) · [RustyDisks](docs/apps/rustydisks.md) · [RustyPhotos](docs/apps/rustyphotos.md) · [RustyStore](docs/apps/rustystore.md) · [RustyMonitor](docs/apps/rustymonitor.md) · [RustyShot](docs/apps/rustyshot.md) · [RustyTerminal](docs/apps/rustyterminal.md) · [Edit Mode](docs/design/NOVA_EDIT_MODE.md) · [componenti](docs/design/componenti.md) · [preferenze](docs/services/preferenze.md) · [stato e piano dell'interfaccia](docs/design/NOVA_UI_IMPLEMENTATION_STATUS.md)
<!-- fine area: desktop -->

<!-- area: applicazioni -->
### Applicazioni e pacchetti

- Un'applicazione è un solo file firmato, che si installa, si aggiorna e si rimuove senza eseguire comandi propri.
- Un amministratore la installa dalle Impostazioni, da un file: prima vede versione, firma e permessi, poi conferma con la password. Nello stesso posto si aggiorna e si rimuove.
- Chi pubblica un'applicazione può cambiare chiave: quella vecchia autorizza la nuova, e da quel momento non vale più.
- All'avvio il sistema ricontrolla la firma e consegna solo i permessi concessi: documenti, rete, microfono, schermo, appunti.
- I caratteri di altre scritture si installano a parte, dallo stesso posto, e li pubblica solo il progetto NOVA OS. Il sistema ne tiene una sola copia in memoria, che ogni applicazione può solo leggere. In QEMU quattro applicazioni in più occupano insieme 7 MiB invece di 48. I testi cinesi, giapponesi e coreani si leggono così nelle finestre delle applicazioni e nei loro titoli, nella scrivania e in RustyTerminal.
- Quando la memoria sta finendo le applicazioni aperte liberano ciò che possono preparare di nuovo, prima quelle nascoste. Nessuna viene chiusa: se non basta, una notifica dice quali ne usano di più. In QEMU, con 918 MiB, si apre così una finestra che prima veniva rifiutata.
- Gli archivi firmati offrono applicazioni e aggiornamenti attraverso la rete.
- Con il [kit per scrivere applicazioni](docs/development/kit-applicazioni.md) si passa da una cartella vuota a un pacchetto firmato senza il repository e senza rete: `nova-sdk new`, `test`, `build` e `package`. Lo stesso progetto si compila per i processori x86-64 e ARM64, e un computer rifiuta il pacchetto dell'altro.
- Un'applicazione suona e, se l'utente lo consente, registra dal microfono con poche righe di Rust. Il modello `suono` del kit è un registratore completo.
- Un'applicazione copia un testo negli appunti e, se l'utente lo consente, legge lo schermo. Il sistema avvisa ogni volta che succede.
- Un'applicazione può usare un servizio, cioè un altro pacchetto senza finestra. Parte con la prima che lo richiede, finisce dopo l'ultima e sa sempre chi gli sta chiedendo qualcosa. Il kit contiene un modello per il servizio e uno per chi lo usa.
- I programmi Rust ordinari usano la libreria standard per file, thread, processi e rete. Il primo di terze parti è `hexyl`.

![Finestra «Scritture» su NOVA OS, con lo stesso testo in giapponese, cinese semplificato, cinese tradizionale e coreano](docs/design/prototipo/nova-os-scritture.jpg)

![RustyTerminal su NOVA OS con titolo, nomi di file e testi in giapponese, cinese e coreano](docs/design/prototipo/nova-os-scritture-terminale.jpg)

*Schermata reale in QEMU, scenario `scritture`: i caratteri arrivano dai pacchetti installati, non dal sistema.*

![Finestra «Contatore» su NOVA OS, con i pulsanti Aggiungi e Azzera](docs/development/kit-contatore.jpg)

*Schermata reale in QEMU: il modello `finestra` del kit, creato, firmato e installato dallo scenario `kit`. Al secondo avvio ritrova il conto.*

![Finestra «Registratore» su NOVA OS, prima senza il permesso e poi con una registrazione di 4,4 secondi](docs/development/kit-registratore.jpg)

*Schermata reale in QEMU: il modello `suono` del kit. A sinistra senza il permesso per il microfono, a destra dopo aver registrato e riprodotto.*

![Finestra «Colori dello schermo» su NOVA OS, prima senza il permesso e poi con l'immagine dello schermo e il colore incollato](docs/development/kit-colori.jpg)

*Schermata reale in QEMU: il modello `schermo` del kit. A sinistra senza il permesso, a destra dopo aver letto lo schermo, copiato il colore con il pulsante e incollato con Ctrl+V.*

![Finestra «Parole» su NOVA OS, con un testo scritto e «Parole: 2. Testi contati finora: 2.»](docs/development/kit-servizio.jpg)

*Schermata reale in QEMU: il modello `cliente` del kit. Le parole le conta un altro pacchetto, il servizio, che ricorda quanti testi ha ricevuto.*

**Limiti:** NOVA OS non ha ancora un proprio archivio di applicazioni. Il kit è sperimentale e per uso interno, finché la licenza non è scelta. RustyStore non controlla se il certificato di un archivio è stato revocato.

**Approfondimenti:** [pacchetti](docs/apps/pacchetti.md) · [kit](docs/development/kit-applicazioni.md) · [gestore delle applicazioni](docs/apps/gestore-delle-applicazioni.md) · [archivi](docs/apps/archivi.md) · [libreria standard](docs/development/libreria-standard.md)
<!-- fine area: applicazioni -->

<!-- area: linux -->
### Programmi per Linux

NOVA OS esegue programmi per Linux x86-64 senza modificarli e senza un kernel Linux. In QEMU svolgono un compito di prova, con lo stesso risultato che danno su Ubuntu:

- `bash` e `dash`, anche con il prompt: Ctrl+C interrompe, Ctrl+Z sospende, `fg` riprende;
- `less` e l'editor `nano`, a tutto schermo;
- i comandi comuni, come `ls`, `cp`, `grep`, `sed`, `find` e `tar`;
- `git`, `python3.12`, `perl` e `curl`;
- `aplay`, `arecord` e `mpg123`, che suonano e registrano senza configurazione, tramite ALSA o OSS, e i programmi che usano PulseAudio. Il microfono richiede il permesso;
- programmi con finestre che usano Wayland, come la calcolatrice `galculator` e gli editor `l3afpad` e `featherpad`, scritti con GTK e Qt. La cornice è quella di NOVA OS, il testo segue la tastiera scelta nel sistema, e si copia e incolla tra questi programmi e gli altri. Dentro la stessa finestra il testo si trascina, con il mouse o con il dito;
- lo stesso testo [si trascina anche verso le applicazioni di NOVA OS](docs/display/finestre.md#da-una-finestra-allaltra) e da queste, per esempio nella ricerca di RustyFiles. Un documento passa da RustyFiles a un programma che può già leggere i documenti. Prima del rilascio il programma sotto al puntatore sa solo se è un testo o un documento, mai che cosa contiene;

![Una lettera trascinata da RustyFiles sulla finestra di un programma per Linux, e l'inizio del suo contenuto dopo il rilascio](docs/design/prototipo/nova-os-trascinare-linux.jpg)

*Schermate reali in QEMU, affiancate, con un programma di prova che disegna ogni lettera come un quadrato colorato.*

- [WordCraft](docs/apps/artcraft.md), una delle applicazioni di ArtCraft chieste per RustyStore: la versione ufficiale si apre, scrive, copia, incolla e salva nei Documenti. Disegna con il processore, senza scheda grafica.

![WordCraft in NOVA OS, con un documento salvato](docs/design/prototipo/nova-os-wordcraft.jpg)

*Schermata reale in QEMU. Il pacchetto si prepara con un comando e non è ancora pubblicato.*

- [GridCraft, DeckCraft e PDFCraft](docs/apps/artcraft.md), per fogli di calcolo, presentazioni e PDF: le versioni ufficiali si aprono, le prime due salvano e la terza mostra un PDF. Per aprire e salvare compare la finestra di NOVA OS, che ora serve anche a WordCraft.

![GridCraft in NOVA OS: la finestra di sistema con cui si sceglie dove salvare il foglio](docs/design/prototipo/nova-os-gridcraft.jpg)

*Schermata reale in QEMU.*

- le altre quattordici [applicazioni di ArtCraft](docs/apps/artcraft.md), tra cui PhotoCraft, VectorCraft, FilmCraft e SoundCraft: le versioni ufficiali si aprono. StencilCraft non si chiude ancora dai suoi pulsanti e lavorare a un documento vero è da provare;
- [NotepadRR](docs/apps/notepadrr.md), un editor di testi e codice simile a Notepad++: la versione ufficiale si apre, scrive e salva con la finestra di NOVA OS.

![NotepadRR in NOVA OS, con la finestra di sistema per salvare](docs/design/prototipo/nova-os-notepadrr.jpg)

*Schermata reale in QEMU.*

- [RSCode](docs/apps/rscode.md), Visual Studio Code rifatto in Rust: la versione ufficiale apre una cartella, modifica un file e lo salva. Estensioni nuove, Git e terminale interno non funzionano ancora o sono da provare.

![RSCode in NOVA OS, con una lettera modificata nella cartella Documenti](docs/design/prototipo/nova-os-rscode.jpg)

*Schermata reale in QEMU.*

- [VSCodium](docs/apps/vscodium.md), Visual Studio Code compilato dal solo codice libero: la versione ufficiale apre una cartella, modifica un file, lo salva e ha una shell nel terminale interno. È in italiano, registra le modifiche con Git e installa estensioni da un file. È più lenta che su Linux, non riceve ancora la rete e non ha il debug.

![VSCodium in NOVA OS, con una lettera modificata e una shell nel terminale interno](docs/design/prototipo/nova-os-vscodium.jpg)

*Schermata reale in QEMU.*

- [Brave](docs/apps/brave.md), un browser che blocca annunci e tracciatori: la versione ufficiale apre un sito simulato, scarica un file e riproduce un film. Ogni pagina si legge in un processo senza permessi, e la sua pagina interna lo conferma. È più lento che su Linux, ma la scrittura non si ferma più mentre altri programmi usano il disco. Siti veri e video si aprono in QEMU su un computer Windows; un computer fisico è da provare.

![Brave in NOVA OS: la sua pagina interna indica quali protezioni sono attive](docs/design/prototipo/nova-os-brave.jpg)

*Schermata reale in QEMU.*

- programmi [formati da più processi](docs/compat/programmi-linux.md#programmi-che-collaborano), che si scambiano messaggi con file allegati, usano la stessa memoria e si attendono a vicenda. Li usano RSCode, VSCodium e Brave. Un'applicazione non vede mai i messaggi e la memoria di un'altra;
- programmi con più thread [sullo stesso file](docs/decisions/0361-attese-del-disco-nei-programmi-linux.md): in QEMU scritture, letture e aggiunte grandi fatte insieme non si mescolano e non finiscono nel file sbagliato;
- programmi che chiudono i propri processi [senza permessi](docs/compat/programmi-linux.md#processi-senza-permessi), come fa Chromium per leggere le pagine. In QEMU VSCodium e Brave funzionano con questa protezione accesa;
- [Claude Code](docs/apps/claude-code.md), il programma di Anthropic per scrivere codice dal terminale: la versione ufficiale si apre in RustyTerminal, riceve i messaggi e chiede l'accesso. Con un account vero va ancora provato.

![Claude Code in RustyTerminal, con un messaggio e la richiesta di accesso](docs/design/prototipo/nova-os-claude-code.jpg)

*Schermata reale in QEMU. Ognuno scarica il programma da Anthropic: NOVA OS non lo distribuisce.*

![Un editor di Ubuntu, scritto con GTK, in una finestra di NOVA OS](docs/design/prototipo/nova-os-programma-linux.jpg)

Si possono anche installare come applicazioni, con gli stessi permessi delle altre.

**Limiti:** non funzionano i programmi con finestre che usano solo X11 o richiedono una scheda grafica, e quelli che richiedono il kernel Linux, come i contenitori. L'[elenco delle prove](docs/compat/programmi-provati.md) indica versioni e compiti.

**Approfondimenti:** [funzionamento e chiamate tradotte](docs/compat/programmi-linux.md), [terminale](docs/compat/terminale.md)
<!-- fine area: linux -->

<!-- area: installazione -->
### Installazione, aggiornamenti e riparazione

- Un programma con finestra e mouse lo installa da un supporto avviabile: si sceglie il disco, si legge che cosa si perde e che cosa resta, e si conferma. Se lo spazio basta, propone di installare accanto a ciò che c'è già.

![Riepilogo prima dell'installazione: la partizione che verrà cancellata, quelle nuove e la spunta di conferma](docs/design/prototipo/nova-os-installazione.jpg)

*Riepilogo prima di installare, in QEMU.*

- Si può installare anche senza vedere lo schermo: Ctrl+Sistema+Invio accende una voce italiana, che legge tutto ciò che verrà cancellato prima della conferma. Bastano i tasti.
- Se vuoi, cifra documenti e applicazioni: a ogni accensione serve una frase, e una chiave di recupero si conserva su carta. È [sperimentale](docs/storage/volumi-cifrati.md) e all'inizio è spento.
- La frase si cambia all'accensione. Se l'hai dimenticata basta la chiave di recupero. Anche il supporto di riparazione apre i documenti cifrati, per copiarli o correggerli.

![Installazione con i documenti cifrati: la chiave di recupero da copiare e la frase chiesta all'accensione](docs/design/prototipo/nova-os-cifratura.jpg)

*Schermate reali in QEMU, affiancate. La chiave è di prova.*

![Frase cambiata all'accensione e documenti cifrati aperti dal supporto di riparazione](docs/design/prototipo/nova-os-cifratura-cambio.jpg)

*Cambio della frase e riparazione di un disco danneggiato, in QEMU.*

- Si installa anche nei computer non recenti, senza firmware UEFI. Lì occupa tutto il disco, e una versione nuova si installa solo dal supporto. Provato in QEMU, in un computer simulato del 2008.

![Scelta del disco in un computer senza firmware UEFI: resta solo «Su tutto il disco», e la finestra spiega perché](docs/design/prototipo/nova-os-senza-uefi.jpg)

*Schermata reale in QEMU, in un computer senza UEFI.*

- Conserva due versioni del sistema. Se quella nuova non riesce ad avviarsi, torna da sola alla precedente.
- Cerca le nuove versioni su un server, le scarica e controlla che siano autentiche prima di installarle. Se la connessione si interrompe, riprende da dove era arrivato.
- Al primo accesso ogni utente sceglie se cercarle una volta al giorno: prima non contatta nessun server. Quando ce n'è una, la scrivania avvisa una volta sola e un amministratore la installa dalle Impostazioni. Provato in QEMU con un server di prova: la domanda comparirà quando esisterà quello pubblico.

![Domanda sulla ricerca giornaliera, avviso di una nuova versione e pagina Aggiornamenti delle Impostazioni](docs/design/prototipo/nova-os-ricerca-versioni.jpg)

*Schermate reali in QEMU, con un server di prova.*

- Un comando prepara i file di una nuova versione, con le licenze di tutte le librerie. Non pubblica nulla: il server sarà un repository pubblico e gratuito su GitHub, non ancora aperto.
- Un amministratore installa una nuova versione dalle Impostazioni, da un file: si copia accanto a quella in uso mentre il computer resta utilizzabile, e si prova al riavvio. Se non parte, il computer torna a quella precedente.
- Gli aggiornamenti sono firmati. Il volume del sistema è in sola lettura, e ogni sua parte si controlla prima di usarla: un servizio alterato non parte.
- Con la stessa finestra si ripara un disco che non parte più. Prima si possono copiare i documenti su un disco USB, poi si corregge la tabella delle partizioni, si controllano i documenti, si torna alla versione precedente o si reinstalla il sistema conservando i dati. Ogni correzione si conferma, e nessuna elimina dei documenti.
- Il supporto funziona anche da una chiavetta, e non modifica gli altri dischi USB collegati.
- Il sistema completo può anche partire da una chiavetta, dove restano file e preferenze. Porta con sé anche la voce del lettore dello schermo. Un comando ne crea il contenuto in un file da copiare. I dischi interni del computer non vengono modificati. Se la chiavetta viene tolta, il sistema riparte quando la si ricollega. La stessa chiavetta parte anche nei computer non recenti, senza firmware UEFI e senza USB 3.0.
- Dal menu della chiavetta si può anche [provare il computer](docs/boot/avvio-da-chiavetta.md#prove-del-computer): dodici controlli di memoria, processori e isolamento, senza toccare i dischi, con l'esito sullo schermo. La chiavetta contiene anche NOVA Browser, se chi la prepara lo ha compilato.

![Le prove del computer riuscite, con la durata di ognuna](docs/boot/prove-del-computer.png)

*Schermata reale in QEMU, ritagliata: il primo computer vero non è ancora stato provato.*

**Limiti:** tutto funziona soltanto con dischi virtuali. Nessuna chiavetta vera è stata ancora provata. **Non va installato su un computer.** Con 256 MB di memoria il sistema si avvia, ma tralascia ricerca delle nuove versioni, ora dalla rete e VPN.

**Approfondimenti:** [installazione](docs/boot/installazione.md) · [versioni del sistema](docs/boot/versioni-del-sistema.md) · [supporto](docs/boot/supporto.md) · [avvio da una chiavetta](docs/boot/avvio-da-chiavetta.md) · [riparazione](docs/boot/riparazione.md)
<!-- fine area: installazione -->

<!-- area: sicurezza -->
### Utenti, permessi e segreti

- Utenti amministratori, standard e ospiti, senza account esterni. Le password sono protette con Argon2id.
- Una risorsa non concessa non è raggiungibile: l'applicazione non riceve alcun mezzo per chiederla.
- Password e chiavi affidate al sistema sono cifrate e si aprono solo con la password dell'utente.
- Un registro locale conserva le operazioni importanti per la sicurezza.
- Con Secure Boot il computer rifiuta un programma di avvio, un kernel o un driver di avvio alterati, e se una versione del sistema ha il caricatore manomesso parte l'altra. Per ora funziona **solo in QEMU con chiavi di prova**: nessun disco che si può creare oggi è firmato.

![RustySecurity in NOVA OS: le protezioni del computer e il registro delle operazioni, con un accesso non riuscito](docs/design/prototipo/nova-os-sicurezza.jpg)

*Schermate reali in QEMU, affiancate. A sinistra Secure Boot è attivo, con chiavi di prova. Le operazioni dei giorni precedenti sono di prova.*

- RustySecurity mostra che cosa protegge il computer e dice anche che cosa manca. Riconosce un disco cifrato. Dell'avvio chiede al firmware se Secure Boot è attivo, spento o sconosciuto. Un amministratore vi legge il registro e vi cerca un nome o una data, dopo aver riscritto la password, senza poterlo cambiare, e anche la lettura resta registrata.

- Il codice che legge dischi, pacchetti, risposte di rete, dispositivi e testo del terminale si prova con milioni di dati alterati: `cargo nova fuzz`. Ha già trovato e fatto correggere sette errori, tre dei quali permettevano a un altro computer di fermare la rete.
- Ogni libreria esterna è registrata con la sua licenza, e `cargo nova dependencies` cerca tra tutte quelle con vulnerabilità note: il 27 dicembre 2026 non ce n'erano.
- Il kernel si esamina con GDB: `cargo nova debug` lo avvia fermo, e il debugger ne mostra funzioni, righe del codice e valori.
- Chiunque può compilare lo stesso codice e controllare, con `cargo nova fingerprints`, di ottenere gli stessi file.
- In un'altra prova più programmi insieme chiamano il kernel a caso: nessuno riesce a interromperlo o a fargli perdere memoria.

**Limiti:** i file dell'utente sono cifrati solo se lo si sceglie [durante l'installazione](docs/storage/volumi-cifrati.md). È una funzione sperimentale, provata solo in QEMU, e attende la revisione di un esperto. Senza Secure Boot, per ora attivo solo in due prove, chi può scrivere sul disco può sostituire anche le impronte con cui il sistema si controlla.

**Approfondimenti:** [identità](docs/services/identita.md) · [permessi](docs/services/permessi.md) · [segreti](docs/services/segreti.md) · [registro delle operazioni](docs/services/registro-delle-operazioni.md) · [RustySecurity](docs/apps/rustysecurity.md) · [avvio protetto](docs/boot/versioni-del-sistema.md#avvio-protetto) · [prove con dati alterati](docs/development/prove-con-dati-alterati.md)
<!-- fine area: sicurezza -->

<!-- area: browser -->
### Browser e password

![RustyVault in NOVA OS: le password conservate, e una voce con la password copiata](docs/design/prototipo/nova-os-rustyvault.jpg)

*Schermate reali in QEMU, affiancate, con password inventate.*

RustyVault conserva le password in un archivio cifrato, che si apre con una password principale o con una chiave di recupero. Si chiude dopo cinque minuti, non ha la rete e toglie dagli appunti una password copiata dopo un minuto. L'archivio cifrato si salva dove vuoi ed è compreso nelle copie di sicurezza. Su un altro computer lo riprendi da una copia, che RustyVault rifiuta se è alterata. **È una versione di prova:** la cifratura attende il controllo di un esperto.

![NOVA Browser in NOVA OS: un modulo con il menu aperto, e la stessa pagina con un altro tema e ingrandita](docs/design/prototipo/nova-os-browser.jpg)

*Schermate reali in QEMU, affiancate.*

![Un sito vero aperto in NOVA OS, e un sito con il certificato scaduto che non si apre](docs/design/prototipo/nova-os-siti.jpg)

*A sinistra un sito vero, a destra uno simulato. In QEMU.*

![Hackage e RubyGems aperti in NOVA Browser, con la connessione cifrata](docs/design/prototipo/nova-os-siti-veri.jpg)

*Due siti veri su Internet, in QEMU, dallo scenario `browser-veri`.*

![Impostazioni di NOVA Browser, e l'avviso di un sito](docs/design/prototipo/nova-os-browser-impostazioni.jpg)

*Le impostazioni del browser e la notifica di un sito, in QEMU.*

![Cronologia di NOVA Browser, con le pagine visitate oggi](docs/design/prototipo/nova-os-browser-cronologia.jpg)

*La cronologia del browser, con pagine di prova: schermata di riferimento della prova in QEMU, che la confronta punto per punto.*

![Web Shield dice quante richieste ha fermato, e un sito con un nome quasi uguale a un altro](docs/design/prototipo/nova-os-web-shield.jpg)

*Web Shield e l'avviso su un nome ingannevole, in QEMU. I siti sono di prova.*

![Una pagina di accesso con la password scelta in RustyVault, e il riquadro per metterla nel campo](docs/design/prototipo/nova-os-browser-password.jpg)

*Una password di RustyVault in una pagina, in QEMU. Sito e password sono di prova.*

![nodejs.org e crates.io, prima e dopo le correzioni: compaiono logo, icone, titolo, disegni e numeri di riga](docs/design/prototipo/nova-os-resa.jpg)

*Due siti veri prima e dopo le correzioni della [decisione 0301](docs/decisions/0301-resa-dei-siti.md), con lo stesso browser su Linux.*

NOVA Browser apre i siti. **È una versione di prova**, non ancora per l'uso quotidiano: finora ha funzionato in QEMU, con siti simulati e con sedici siti veri. Repubblica, Amazon e ANSA si vedono bene; GitHub e Reddit male, e in Stack Overflow non si entra: vedere l'[elenco](docs/browser/nova-browser.md#siti-veri). Quattro si riaprono in QEMU con una [prova](docs/browser/nova-browser.md#a-ogni-prova) che confronta ogni punto con Linux. Sono pronti:

- la finestra, in Rust: barra dell'indirizzo, indietro, avanti, ricarica, pagina iniziale, con mouse, dita e tastiera. Le parole che non sono un indirizzo si cercano con uno di sette motori, a scelta;
- le schede, fino a 32, che si aprono anche da un collegamento;
- i preferiti, nella pagina iniziale;
- la cronologia di 30 giorni, cifrata: si cerca, e si elimina per pagina, sito o periodo;
- la ricerca di un testo nella pagina;
- l'ingrandimento delle pagine, di una scheda o di tutte;
- i file da scaricare: il browser chiede prima, e tu scegli dove salvarli;
- le impostazioni: motore di ricerca, cookie, dati e copie da eliminare per tutti i siti o per uno solo;
- le notifiche dei siti, solo di quelli che accetti, e [altri permessi per sito](docs/decisions/0372-permessi-per-sito.md): suono, altre schede, file e accesso ricordato;
- la cifratura: ogni connessione la apre e la controlla il browser, non il motore. Un certificato scaduto, falso o di un altro sito ferma tutto, e l'avviso dice perché;
- [Web Shield](docs/browser/nova-browser.md#web-shield): ferma pubblicità e statistiche di altri siti, con un'eccezione per sito e tre modalità, e avvisa se il nome di un sito, una pagina o un file possono ingannare. Decide tutto il computer, senza inviare indirizzi, e non riconosce ogni truffa;
- la protezione tra siti: un inserzionista non ti riconosce da un sito all'altro, e nessuna pagina raggiunge il router o i dispositivi di casa. Se la memoria basta, ogni sito ha [un motore isolato suo](docs/decisions/0371-un-motore-per-ogni-sito.md), con i soli suoi cookie;
- il motore, Servo, che disegna testo, icone, moduli e JavaScript come su Linux, e può usare fino a 2,5 GiB di memoria. La prima volta prepara per qualche secondo i programmi con cui disegna; poi li [ritrova già pronti](docs/decisions/0313-programmi-per-disegnare.md) e le pagine non si fermano. Le [funzioni che gli mancano](docs/decisions/0308-funzioni-mancanti.md) le aggiunge il browser: così, per esempio, si vedono i risultati di una ricerca su YouTube;
- audio e video nei [formati liberi](docs/decisions/0324-audio-e-video.md), VP9, Opus, Vorbis, FLAC, MP3 e WAV, decodificati da librerie in Rust dentro al motore isolato. Un video con il suono parte solo dopo un clic. Un sito può [consegnare il film a tratti](docs/decisions/0325-film-a-tratti.md), come fa YouTube. Nella prima prova con una persona i film andavano a scatti: un [difetto](docs/decisions/0339-immagini-che-seguono-il-suono.md) è corretto, ma la causa su quel computer non è ancora certa;
- i programmi [WebAssembly](docs/decisions/0329-webassembly.md) delle pagine, con un interprete in Rust che non genera codice: più lento degli altri browser, ma senza indebolire il motore;
- date e numeri in italiano, anche quando la pagina non indica una lingua, e una misura dello schermo su cui i siti si possono regolare;
- il suo isolamento: non vede rete, documenti né altri programmi. Se si blocca o si comporta male, «Riapri» ne avvia un altro, e le altre applicazioni non se ne accorgono;
- la riservatezza: usa Internet solo con il tuo permesso, conserva cifrati i cookie con una scadenza e la cronologia, se non lo impedisci, dimentica il resto quando chiudi la finestra, e invia ciò che scrivi solo quando premi Invio. Una pagina non può disegnare sulla barra né leggere gli appunti;
- le password di RustyVault: una [finestra di sistema](docs/decisions/0359-password-di-rustyvault-nel-browser.md) mostra solo quelle del sito aperto, e la metti tu nel campo. Il browser non legge l'archivio.

**Limiti:** non fa parte del sistema: è [in un pacchetto a parte](docs/decisions/0229-servo-in-nova-os.md) di circa 390 MB, non ancora distribuito. Richiede 700 MiB di memoria libera, altrimenti non si apre e lo spiega. Alcuni siti si vedono male. Un certificato revocato si riconosce solo se arriva l'elenco di chi lo garantiva, e i riquadri di altri siti dentro a una pagina ne usano il motore. Manca una finestra che non ricordi nulla, e si scaricano file fino a 64 MB, uno alla volta. Il lettore dello schermo non legge ancora le pagine. Le password di altri programmi non si importano.

**Approfondimenti:** [NOVA Browser](docs/browser/nova-browser.md) · [motore](docs/browser/motore.md) · [studio su Servo](docs/browser/studio-servo.md) · [motore e nome del browser](docs/decisions/0089-motore-e-nome-del-browser.md) · [RustyVault](docs/apps/rustyvault.md) · [regole delle password](docs/decisions/0086-regole-delle-password.md)
<!-- fine area: browser -->

<!-- area: intelligenza -->
### Intelligenza artificiale, facoltativa

- Resta spenta finché l'utente non la accende nelle Impostazioni. Da spenta non occupa memoria, e NOVA OS funziona allo stesso modo.
- Un modello linguistico installato come un'applicazione risponde a una domanda **sul computer, senza rete**.
- L'utente decide che cosa può leggere, una cosa alla volta e per un'ora, un giorno o finché non lo toglie: stato del computer, documenti, domande precedenti. All'inizio è tutto vietato. Sotto ogni risposta si vede che cosa è stato letto.
- Le domande si ricordano solo con il permesso, e si cancellano quando si vuole. Le password di RustyVault restano sempre escluse.
- Il programma che esegue il modello rinuncia a file, rete e avvio di altri programmi prima della prima risposta. Poi controlla che ogni tentativo fallisca, altrimenti non risponde.
- **NOVA Assistant** esegue comandi scritti in italiano: apre applicazioni e impostazioni e cerca tra i documenti, anche ad AI spenta. Le domande le passa al modello. Dalle risposte del modello non parte mai nulla: al massimo compare un pulsante.
- «Riordina la cartella Viaggi» mostra **l'elenco esatto** degli spostamenti, per tipo o per mese. I file si spostano solo dopo la conferma, nulla si elimina, e «Annulla» li riporta dov'erano.
- Un'applicazione creata con il [kit](docs/development/kit-applicazioni.md) può fare domande al modello, se l'utente lo permette. Non riceve i dati dell'utente, e le sue domande non si ricordano.
- Quando si spegne, la memoria torna libera. Lo fa anche da solo, dopo due minuti senza domande.

![Impostazioni di NOVA OS: l'intelligenza artificiale accesa risponde a una domanda](docs/design/prototipo/nova-os-intelligenza.jpg)

*Schermata reale in QEMU, senza rete. Risponde Qwen3 1.7B, un modello vero usato per lo sviluppo.*

![NOVA Assistant in NOVA OS: una domanda con la risposta del modello, e i comandi già eseguiti](docs/design/prototipo/nova-os-assistente.jpg)

*Schermata reale in QEMU, con il modello minuscolo delle prove.*

![RustyFiles in NOVA OS: l'elenco di un riordino da confermare](docs/design/prototipo/nova-os-riordino.jpg)

*Schermata reale in QEMU.*

![Finestra «Domande» su NOVA OS, prima senza il permesso e poi con la risposta del modello](docs/development/kit-domande.jpg)

*Schermata reale in QEMU: il modello `domanda` del kit, con il modello linguistico minuscolo delle prove.*

**Consigli, anche con l'AI spenta:** RustyMonitor e RustySecurity dicono che cosa conviene fare quando la memoria manca, un'applicazione lavora senza sosta o qualcuno sbaglia molte password. Sono regole fisse, mostrano i numeri da cui vengono e non cambiano nulla da sole.

![RustyMonitor in NOVA OS: il consiglio su un'applicazione che lavora senza sosta](docs/design/prototipo/nova-os-consigli.jpg)

*Schermata reale in QEMU.*

**Limiti:** NOVA Assistant riconosce le frasi previste, non ogni modo di dirle. Il modello di sviluppo, Qwen3 1.7B, usa da 2,3 a 2,5 GB di memoria e può sbagliare. In QEMU ha risposto a una domanda, ma con il processore emulato: la velocità è misurata solo su Linux. Quello definitivo non è ancora scelto. Di un documento legge solo l'inizio, e solo se è testo semplice. Serve un processore con AVX2.

**Approfondimenti:** [intelligenza artificiale locale](docs/ai/ai-locale.md), [NOVA Assistant](docs/apps/nova-assistant.md), [regole dei consigli](docs/decisions/0358-consigli-con-regole-fisse.md)
<!-- fine area: intelligenza -->

## Direzione visiva

Un solo Design System e tre temi: NOVA Pure, chiaro; NOVA Cosmic, blu notte e viola; NOVA Deep Blue, blu profondo e ciano.

> **Le tre immagini seguenti sono riferimenti di progetto, non schermate del sistema.** Il desktop che mostrano non esiste ancora e i dati sono dimostrativi.

**NOVA Pure**

![Riferimento visivo del tema NOVA Pure](docs/design/references/nova-ui-pure.png)

**NOVA Cosmic**

![Riferimento visivo del tema NOVA Cosmic](docs/design/references/nova-ui-cosmic.png)

**NOVA Deep Blue**

![Riferimento visivo del tema NOVA Deep Blue](docs/design/references/nova-ui-deep-blue.png)

Il [prototipo](docs/design/prototipo/README.md) mostra a che punto è il disegno di queste interfacce in Rust. Misure, marchio e icone sono nella [documentazione grafica](docs/design/README.md), le ricostruzioni statiche tra i [mockup](docs/design/mockups/README.md).

## Architettura

Il kernel gestisce memoria, processori e comunicazione. Tutto il resto sono programmi separati: se uno si interrompe, nella maggior parte dei casi riparte senza fermare il sistema.

```mermaid
flowchart TD
    APP["Applicazioni native e per Linux"]
    SRV["Servizi: file, rete, audio, finestre,<br>identità, permessi, segreti, pacchetti"]
    SYS["Programma iniziale e gestori"]
    DRV["Driver isolati"]
    KER["Kernel: memoria, processi, messaggi, interrupt"]
    HW["Dispositivi, oggi virtuali"]

    APP -->|"solo con permesso"| SRV
    SYS -->|avvia e controlla| SRV
    SYS -->|avvia e controlla| DRV
    SRV --> DRV
    APP & SRV & SYS & DRV -->|chiamate| KER
    DRV --> HW
    KER --> HW
```

| Cartella | Contenuto |
|---|---|
| [`boot/`](boot) | Avvio, versioni del sistema, installazione e riparazione |
| [`kernel/`](kernel) | Kernel e sue librerie |
| [`drivers/`](drivers) | Driver, protocolli dei dispositivi e gestore |
| [`services/`](services) | Programma iniziale, servizi, identità, permessi e segreti |
| [`storage/`](storage) | Filesystem, servizio dei file, volumi e copie |
| [`network/`](network) | Protocolli e servizio di rete |
| [`audio/`](audio) | Servizio audio e suoni di sistema |
| [`display/`](display) | Protocollo delle finestre |
| [`graphics/`](graphics/README.md) | Servizio grafico, temi, componenti e prototipo |
| [`applications/`](applications) | Pacchetti, archivi e gestore delle applicazioni |
| [`compat/`](compat) | Programmi per Linux |
| [`voice/`](voice/nova-voice) | Voci italiane del lettore dello schermo |
| [`intelligence/`](intelligence) | Intelligenza artificiale locale: servizio e programma isolato dei modelli |
| [`terminal/`](terminal) | Terminale: regole, collegamento ai programmi e schermo |
| [`userland/`](userland) | Libreria di base, sessione e programmi di prova |
| [`tools/`](tools) | `cargo nova`: controlli, build, immagini e prove |
| [`third_party/`](third_party/README.md) | Librerie esterne modificate |

## Compilare e provare

Servono Rust, QEMU, OVMF, mtools ed e2fsprogs. La [guida per Windows e WSL2](docs/development/ambiente-windows-wsl.md) prepara tutto, e indica [quanto spazio](docs/development/ambiente-windows-wsl.md#spazio-su-disco) occorre: almeno 30 GB. Poi, dal terminale di Ubuntu:

```sh
cargo nova check                       # formattazione, clippy e test
cargo nova run                         # avvia il kernel in QEMU e controlla il risultato
cargo nova run --scenario finestre     # prova le finestre nel sistema completo
cargo nova scenarios                   # esegue tutti gli scenari
cargo nova desktop --kvm               # apre NOVA OS in una finestra, per usarlo
```

I primi quattro verificano il sistema da soli e mostrano i risultati nel terminale. Con l'ultimo il sistema si usa davvero: si crea un utente, si aprono applicazioni e si ritrova tutto la volta successiva. In WSL2 la finestra si apre sul desktop di Windows, a cui passano anche i suoni. L'elenco completo è in [Build e test](docs/development/build-e-test.md).

Le prove si svolgono solo in macchine virtuali: le immagini create non vanno copiate su dischi o chiavette.

## Obiettivi

- Un desktop moderno e accessibile, con identità visiva propria.
- Sicurezza strutturale: processi isolati, privilegi minimi, permessi revocabili.
- Funzioni essenziali disponibili senza account, cloud, AI o connessione.
- Telemetria disattivata per impostazione predefinita.
- Aggiornamenti atomici con possibilità di tornare indietro.
- Applicazioni native e compatibilità progressiva con quelle Linux.

## Documenti generali

I documenti di ogni area sono nella sua sezione.

| Documento | Contenuto |
|---|---|
| [Specifica REV20](NOVA_OS_CLAUDE_CODE_MASTER_SPECIFICATION_REV20.md) | Riferimento vincolante del progetto |
| [Stato del progetto](docs/stato-del-progetto.md) | Che cosa funziona, lavoro non ancora unito, che cosa resta e come ripartire da zero |
| [Avanzamento del lavoro](docs/avanzamento.md) | Voci fatte e da fare, fase per fase |
| [Registro delle decisioni](docs/decisions/README.md) | Decisioni approvate, proposte e punti aperti |
| [Ambiente Windows/WSL2](docs/development/ambiente-windows-wsl.md) | Preparazione del computer di sviluppo |
| [Build e test](docs/development/build-e-test.md) | Comandi e scenari |
| [Kit per scrivere applicazioni](docs/development/kit-applicazioni.md) | Creare, provare e pubblicare un'applicazione |
| [Registro degli strumenti](docs/development/strumenti.md) | Versioni, fonti e licenze degli strumenti |
| [Progettazione grafica](docs/design/README.md) | Design System, temi, marchio e piano dell'interfaccia |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Branch, commit e revisione |
| [CLAUDE.md](CLAUDE.md) | Istruzioni per lo sviluppo con Claude Code |
| [SECURITY.md](SECURITY.md) | Regole di sicurezza del repository |
| [Inventario delle licenze](LICENSES/README.md) | Dipendenze e componenti di terze parti |

## Come si aggiorna questa pagina

Ogni pull request aggiorna il README, con un'immagine o una descrizione di ciò che cambia, e la statistica di avanzamento. Le regole sono in [CONTRIBUTING.md](CONTRIBUTING.md#readme).

## Licenza

La licenza di NOVA OS non è ancora stata scelta. Finché non lo sarà, il repository non concede permessi di riutilizzo del codice o dei documenti.
