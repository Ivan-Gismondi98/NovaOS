# Scrivania

La barra, il dock, il launcher e i menu. Le scelte e i motivi sono nelle decisioni [0102](../decisions/0102-barra-dock-e-ripartenza.md), [0103](../decisions/0103-launcher-e-uscita.md), [0107](../decisions/0107-notifiche.md), [0108](../decisions/0108-controlli-rapidi.md) e [0260](../decisions/0260-ricerca-sopra-alle-finestre.md).

![Tre scrivanie: in NOVA Pure due finestre, barra in alto e dock in basso; in Cosmic il dock a sinistra; in Deep Blue il menu Finestre aperto, con il testo grande](../design/prototipo/nova-os-scrivania.jpg)

*Schermate reali in QEMU, affiancate, con due applicazioni di prova.*

| Parte | Compito |
|---|---|
| `graphics/nova-desktop` | La scrivania: che cosa mostrare, che cosa fare a ogni comando, collegamento ai servizi |
| `graphics/nova-desktop-test` | Prova in QEMU, con un'applicazione e un guasto a comando |
| `graphics/nova-window-manager`, `desktop.rs` | Posto delle superfici fisse, spazio riservato, elenco delle finestre |
| `applications/nova-app-manager` | Avvio della scrivania e ripartenza dopo un'interruzione |

## Che cosa contiene

| Parte | Contenuto |
|---|---|
| Barra | Applicazioni, menu Finestre, ricerca, ora, Controlli rapidi, notifiche, menu dell'utente |
| Dock | Tre parti: [«Applicazioni»](#applicazioni-dal-dock) e quelle preferite; le altre aperte e le finestre ridotte a icona; il [Cestino](rustyfiles.md). Un segno indica le applicazioni aperte, e il nome compare quando se ne indica una. In basso o a sinistra, secondo le [preferenze](../services/preferenze.md) o il tema. Si modifica con [Edit Mode](../design/NOVA_EDIT_MODE.md) |
| [Ricerca](#ricerca) | Applicazioni, impostazioni, comandi e documenti, sopra a ogni finestra |
| Launcher | Ricerca, applicazioni preferite, recenti e installate, uscita |
| Menu Finestre | Finestre aperte, dall'ultima usata: sceglierne una la porta davanti, anche se è ridotta a icona |
| [Controlli rapidi](#controlli-rapidi) | Rete, volume, Non disturbare, versione del sistema |
| [Notifiche](#notifiche) | Avviso nell'angolo, elenco, Non disturbare |
| Menu dell'utente | [Impostazioni](impostazioni.md), blocco dello schermo, uscita, riavvio e spegnimento |

Al passaggio del puntatore l'icona indicata del dock cresce, le vicine crescono un po' meno, e tutte tornano com'erano quando il puntatore esce ([decisione 0254](../decisions/0254-ingrandimento-del-dock.md)). Non succede con le dita, in Edit Mode o se nelle Impostazioni si riducono o si spengono le animazioni.

![Il dock in basso e a sinistra: l'icona sotto al puntatore è la più grande, le vicine crescono meno](../design/prototipo/nova-os-dock.jpg)

Un'applicazione già aperta torna davanti. Se è già in uso si passa alla sua finestra successiva. Se non si avvia, un avviso dice perché.

### Finestre ridotte a icona

Tra le applicazioni e il Cestino il dock mostra in miniatura le finestre ridotte a icona, con l'icona dell'applicazione nell'angolo. Un clic, un tocco o Invio riporta la finestra, anche da un altro desktop. Il contenuto lo disegna il servizio grafico: la scrivania non lo riceve ([decisione 0265](../decisions/0265-dock-in-tre-parti.md)).

![Il dock in basso e a sinistra, con l'elenco delle applicazioni, le finestre ridotte a icona e il Cestino](../design/prototipo/nova-os-dock-tre-parti.jpg)

*Schermate dello scenario `dock`, ritagliate e affiancate.*

### Applicazioni dal dock

La prima icona apre l'elenco di tutte le applicazioni installate, comprese quelle del sistema, in ordine alfabetico. Si può scrivere subito per cercarne una. Un clic o Invio la apre e chiude l'elenco; Esc lo chiude soltanto.

### Barra e dock a schermo intero

Davanti a una finestra [a schermo intero](../display/finestre.md#schermo-intero) barra e dock non si vedono. Li nasconde il servizio grafico, senza dirlo alla scrivania, che continua a disegnarli: così tornano subito.

### Trascinare le applicazioni nel dock

Un'icona trascinata sul dock dall'elenco, dal launcher o dalle applicazioni aperte resta fissata dove la si lascia: le altre fanno posto. Trascinandola lungo il dock cambia posto; trascinandola fuori si toglie, ma l'applicazione resta installata. Esc annulla. Con le dita, negli elenchi l'icona va tenuta premuta un istante, altrimenti l'elenco scorre. Le scelte sono nella [decisione 0266](../decisions/0266-applicazioni-trascinate-nel-dock.md).

![Un'applicazione trascinata sul dock, che le fa posto; una trascinata fuori, con la scritta «Togli dal dock»; Impostazioni trascinata nel dock di lato](../design/prototipo/nova-os-dock-trascinare.jpg)

*Schermate dello scenario `dock`, ritagliate e affiancate.*

### Trascinare dalle finestre

![In NOVA Pure una cartella trascinata da RustyFiles nel dock, che le fa posto accanto al Cestino; in NOVA Deep Blue una cartella trascinata con un dito sul Cestino, con la scritta «Sposta nel Cestino»](../design/prototipo/nova-os-dock-dalle-finestre.jpg)

*Schermate reali in QEMU, affiancate.*

- Un'applicazione installata, da [RustyStore](rustystore.md), resta fissata dove la si lascia.
- Una cartella dei documenti, da [RustyFiles](rustyfiles.md), resta accanto al Cestino: un clic la apre. Se ne tengono al massimo quattro.
- Qualsiasi elemento di RustyFiles lasciato sul Cestino viene eliminato, e lì si può annullare. Da un disco esterno, che non ha un Cestino, RustyFiles chiede prima conferma.

Una cartella si toglie trascinandola fuori dal dock o con Canc: i documenti restano dove sono. Finché non si lascia l'icona, la scrivania sa solo se è un'applicazione, una cartella o altri documenti, non il nome ([decisione 0267](../decisions/0267-trascinare-dalle-finestre.md)).

### Anteprime

Dopo mezzo secondo su un'applicazione aperta, al posto del nome compaiono le anteprime delle sue finestre: al massimo sei, anche ridotte a icona o in un altro desktop. Un clic porta davanti quella scelta, il pulsante sotto a ognuna la chiude. Se dopo due secondi è ancora aperta, per esempio perché chiede se salvare, viene portata davanti. Il pannello resta mentre il puntatore va dall'icona alle anteprime, e si chiude poco dopo che le ha lasciate. Le disegna il servizio grafico, quindi la scrivania non ne conosce il contenuto ([decisione 0255](../decisions/0255-anteprime-dal-dock.md)).

Con la tastiera, dal dock, la freccia verso l'alto apre le anteprime dell'icona scelta; con il dock a sinistra è quella verso destra. Frecce e Tab scelgono, Invio conferma, Esc torna al dock ([decisione 0269](../decisions/0269-anteprime-chiuse-e-dalla-tastiera.md)). Le dita usano la [panoramica](../display/finestre.md#panoramica).

![Le anteprime sopra a un dock in basso e accanto a un dock a sinistra](../design/prototipo/nova-os-anteprime.jpg)

*Schermate reali in QEMU, ritagliate e affiancate.*

## Ricerca

![La ricerca sopra alle finestre: in NOVA Pure applicazioni, impostazioni e comandi che contengono «ri», con Ricette già scelta; in NOVA Deep Blue, con il testo grande, il risultato scelto con le frecce](../design/prototipo/nova-os-ricerca.jpg)

*Schermate reali in QEMU, affiancate. Appunti e Ricette sono applicazioni di prova.*

Si apre con Sistema+F, con Sistema+Spazio, con Ctrl+Alt+R o con la lente nella barra e si scrive subito. Trova applicazioni, singole impostazioni, comandi e documenti, senza badare ad accenti e maiuscole. Il risultato migliore è in cima e già scelto: Invio lo usa, le frecce ne scelgono un altro. Esc, o un clic altrove, la chiude e la tastiera torna alla finestra di prima.

| Comando | Effetto |
|---|---|
| Blocca lo schermo | Come Sistema+L. Manca a chi non ha una password, per esempio l'ospite |
| Sospendi il computer | Blocca lo schermo e [sospende](../kernel/alimentazione.md#sospensione). È anche nel menu dell'utente. Manca se il computer o l'utente non può |
| Cattura lo schermo | Apre [RustyShot](rustyshot.md), se è installato |
| Attiva o disattiva Non disturbare | Come dai Controlli rapidi |
| Esci, Riavvia, Spegni | Chiedono conferma, con Annulla già scelto |

### Documenti

![La ricerca di NOVA OS trova il documento «orari.txt», scelto con le frecce, e Invio lo mostra in RustyFiles, scelto nella sua cartella e con l'anteprima](../design/prototipo/nova-os-ricerca-documenti.jpg)

*Schermate dello scenario `ricerca-documenti`, affiancate: in QEMU ogni punto è uguale.*

In fondo compaiono al massimo cinque file e cartelle dei Documenti con quel testo nel nome. «Mostra tutti» continua la ricerca in [RustyFiles](rustyfiles.md).

| Risultato | Dove si apre |
|---|---|
| Cartella | In RustyFiles |
| Immagine JPEG o PNG | In [RustyPhotos](rustyphotos.md), se è installato |
| Altro file | In RustyFiles, scelto nella sua cartella e con l'anteprima |

La scrivania legge i nomi al momento, senza un indice. Con 10.000 file la prima ricerca richiede da 4 a 5 secondi in QEMU senza accelerazione, e nel frattempo gli altri risultati ci sono già. I motivi e le misure sono nella decisione [0261](../decisions/0261-documenti-nella-ricerca.md).

Tutto resta nel computer: non usa la rete e non conserva ciò che si cerca.

## Launcher

![Il launcher nei temi NOVA Pure e NOVA Deep Blue: campo di ricerca, applicazioni preferite e recenti, elenco completo, uscita, riavvio e spegnimento](../design/prototipo/nova-os-launcher.jpg)

*Schermate reali in QEMU, affiancate. Le due applicazioni sono di prova.*

![Il launcher trova l'impostazione «Fuso orario», e sceglierla apre le Impostazioni sulla pagina Data e ora](../design/prototipo/nova-os-cerca-impostazioni.jpg)

Si scrive subito: la ricerca guarda nome e descrizione delle applicazioni, senza badare ad accenti e maiuscole, e Invio apre il primo risultato. Sotto le applicazioni ci sono le singole impostazioni, per esempio «fuso orario» o «colore»: sceglierne una apre le Impostazioni sulla sua pagina, o ce le porta se sono già aperte. I motivi sono nella decisione [0248](../decisions/0248-impostazioni-nel-launcher.md). Resta nel computer: non usa la rete.

La puntina accanto a un'applicazione la aggiunge al dock o la toglie. Le preferite sono al massimo dodici, le recenti sei; «Cancella recenti» le dimentica. All'inizio sono NOVA Browser, RustyFiles, RustyStore, RustyTerminal e Impostazioni, se installate. Ogni utente ritrova le proprie dopo il riavvio. Le conserva il [servizio delle preferenze](../services/preferenze.md#applicazioni-preferite-e-recenti), e le conosce solo la scrivania.

## Permessi al primo avvio

Se un'applicazione dichiara dei [permessi](../services/permessi.md) che l'utente non ha ancora scelto, la scrivania li chiede prima di avviarla, uno per volta e con il motivo scritto da chi l'ha creata.

| Risposta | Che cosa accade |
|---|---|
| Non consentire | L'applicazione si apre senza quel permesso, e non lo chiederà più |
| Consenti fino all'uscita | Vale per la sessione in corso |
| Consenti sempre | Vale anche per le prossime. Manca dove il sistema ammette solo una scelta per sessione |

- La prima risposta ha il focus: chi preme Invio senza leggere non concede nulla.
- Una risposta data entro mezzo secondo dalla domanda non vale: un doppio clic non risponde a due domande.
- Esc, o un clic altrove, rimanda: l'applicazione non si avvia e la domanda torna la volta dopo.
- Si chiede solo ciò che NOVA OS applica già: documenti, rete, microfono, schermo, appunti e notifiche.
- Ogni scelta si cambia nelle [Impostazioni](impostazioni.md#permessi).

## Controlli rapidi

![Controlli rapidi di NOVA OS: volume in NOVA Pure con il cavo di rete scollegato, e audio silenzioso in NOVA Deep Blue](../design/prototipo/nova-os-controlli.jpg)

*Schermate reali in QEMU, affiancate.*

| Voce | Che cosa mostra o cambia |
|---|---|
| Rete | Collegata, in attesa di un indirizzo, cavo scollegato o, con il Wi-Fi, non collegata |
| Wi-Fi | La [rete in uso](impostazioni.md#wi-fi), oppure le reti conservate che si sentono, fino a tre, con un interruttore |
| VPN | Le [VPN](impostazioni.md#vpn) dell'utente, con un interruttore. Con una in uso si vede solo quella, e se il server non risponde il traffico risulta fermo |
| Volume | Quello di tutto il computer, con Silenzioso |
| Non disturbare | Come nell'elenco delle [notifiche](#notifiche) |
| NOVA OS | Versione in uso, e quella pronta per il prossimo riavvio |

I valori sono quelli letti dai servizi, di nuovo ogni due secondi finché il pannello è aperto. Se un cambio di volume non riesce, il cursore torna al valore vero e un avviso lo dice. Ciò che il computer non ha risulta «Non disponibile».

## Notifiche

![Notifiche in NOVA OS: l'avviso di un'applicazione in NOVA Pure e quello di un'applicazione che si è interrotta in NOVA Deep Blue](../design/prototipo/nova-os-notifiche.jpg)

*Schermate reali in QEMU, affiancate. Le applicazioni sono di prova.*

L'avviso compare in basso a destra per otto secondi e non prende la tastiera. La campanella nella barra dice quante notifiche sono arrivate e apre l'elenco, dal quale si può:

- aprire l'applicazione che ha inviato la notifica;
- togliere una notifica o cancellarle tutte;
- silenziare un'applicazione, o riattivarla;
- accendere Non disturbare.

Con un'applicazione silenziata, o con Non disturbare, gli avvisi non compaiono ma le notifiche arrivano nell'elenco. Queste due scelte restano dopo il riavvio; le notifiche no, e spariscono con la sessione.

Un'applicazione può inviarne solo con il permesso [`notifiche`](../services/permessi.md#profili). Titolo e testo sono suoi, il nome lo scrive il sistema. Se un'applicazione si interrompe, è la scrivania ad avvisare. Lo stesso vale per una [scheda nuova](impostazioni.md#schede-collegate), finché qualcuno decide.

Al primo accesso la scrivania chiede se cercare le [nuove versioni](impostazioni.md#dalla-rete) una volta al giorno, tranne all'ospite e solo se il computer sa da dove scaricarle. Quando ne trova una avvisa una volta sola.

## Uscita

Prima di uscire, riavviare o spegnere, la scrivania chiede a ogni finestra di chiudersi, così un'applicazione può proporre di salvare. Se dopo cinque secondi qualcuna è ancora aperta, l'utente vede quali e sceglie se annullare o continuare comunque.

## Cronologia degli appunti

![Cronologia degli appunti in NOVA OS: due testi copiati dal terminale, da scegliere con le frecce o con un clic](../design/prototipo/nova-os-cronologia-appunti.jpg)

*Schermata reale in QEMU.*

Sistema+V, oppure Ctrl+Alt+V, elenca i testi copiati o tagliati dopo l'accesso, dal più recente. Con un clic, o con le frecce e Invio, il testo scelto si incolla nella finestra in uso.

- Contiene al massimo 50 testi. Le password copiate da [RustyVault](rustyvault.md) non compaiono.
- Resta solo in memoria: si svuota quando si esce o si spegne, e un altro utente non la vede.
- Le applicazioni non la possono leggere. Le scelte sono nella [decisione 0319](../decisions/0319-cronologia-degli-appunti.md).

## Tastiera

Queste sono le scorciatoie iniziali: ognuno può [cambiarle](../design/NOVA_INTERACTION_SETTINGS.md#scorciatoie).

| Tasti | Effetto |
|---|---|
| Sistema+F, Sistema+Spazio, Ctrl+Alt+R | Apre la ricerca. In una finestra di Windows funziona la terza ([decisione 0262](../decisions/0262-ricerca-da-una-finestra-di-windows.md)) |
| Maiusc+Sistema+Spazio | Apre il launcher |
| Sistema+B | Passa alla barra |
| Sistema+T | Passa al dock |
| Sistema+I | Apre le Impostazioni |
| Sistema+N | Apre le notifiche |
| Sistema+A | Apre i Controlli rapidi |
| Sistema+V, Ctrl+Alt+V | Apre la [cronologia degli appunti](#cronologia-degli-appunti). In una finestra di Windows funziona la seconda |
| Ctrl+Sistema+Spazio | Passa dalle lettere greche o cirilliche a quelle latine, e viceversa |
| Tab, frecce | Cambia elemento |
| Invio, Spazio | Usa l'elemento |
| Esc | Chiude il menu, o torna alla finestra |

Ogni elemento dichiara ruolo, nome e stato, per il futuro lettore schermo.

## Superfici della scrivania

Il gestore delle applicazioni concede un diritto, `is_desktop`, al solo programma che avvia come scrivania. Con quello può:

| Richiesta | Effetto |
|---|---|
| `OpenPanel` | Superficie senza cornice, anche trasparente, sopra a ogni finestra: in alto, in basso, a sinistra, nell'angolo o come menu |
| `Reserve` | Spazio che le finestre ingrandite lasciano libero, al massimo un quarto di ogni lato |
| `Activate` | Porta davanti una finestra |
| `AskToClose` | Chiede a una finestra di chiudersi, come il suo pulsante |
| `TakeKeyboard`, `ReturnKeyboard` | Prende la tastiera per una propria superficie, appena si vede, e la rende |
| `DrawTitle` | Consegna un titolo che il servizio non sa scrivere, con i [caratteri installati](../decisions/0252-caratteri-cjk.md#titoli-delle-finestre) |

Riceve inoltre titolo, applicazione e uso di ogni finestra, mai il contenuto. Un'applicazione che chiede una superficie fissa riceve un rifiuto; se tenta le altre richieste viene scollegata.

## Se si interrompe

Le finestre restano aperte e utilizzabili, e quelle ingrandite non si spostano. Il gestore riavvia la scrivania dopo 250 ms, poi con attese doppie se si interrompe di nuovo. La nuova ritrova applicazioni e finestre. Dopo sei riavvii ravvicinati la sessione finisce; un minuto senza interruzioni azzera il conto.

Se si interrompe il servizio grafico, la scrivania riapre le proprie superfici insieme alle altre finestre.

## Prove

Su Linux: avvio e ritorno delle applicazioni, menu, tastiera, posto del dock, troppe applicazioni, testo al 200%, ruoli e nomi; nel gestore delle finestre, ordine delle superfici, spazio riservato, diritti e limiti.

In QEMU, scenario `scrivania`, con la vera sessione. `cargo nova` confronta ogni punto dello schermo con l'immagine disegnata su Linux dallo stesso codice:

- `mario`, NOVA Pure: icone del dock ingrandite dal puntatore e poi di nuovo a riposo, applicazioni avviate con mouse e tocco, menu e dock usati con la sola tastiera, finestra ingrandita. Il titolo «guasto» interrompe la scrivania cinque volte di seguito: nel frattempo si continua a scrivere nella finestra, poi barra e dock tornano;
- `anna`, NOVA Cosmic: dock laterale, finestra ingrandita accanto, uscita con la sola tastiera;
- `luca`, NOVA Deep Blue con testo al 150%: menu chiuso premendo altrove;
- un'applicazione che chiede una superficie fissa viene rifiutata.

Lo scenario `launcher` continua con lo stesso metodo:

- `mario`, NOVA Pure: aggiunge un'applicazione al dock, ne cerca un'altra e scrive un testo che la fa rifiutare di chiudersi. Riavvia, annulla, poi riavvia comunque. Dopo il vero riavvio della macchina virtuale ritrova dock e recenti, ed esce mentre un'applicazione si chiude da sé;
- `anna`, NOVA Deep Blue con testo al 150%: launcher con la tastiera, ricerca senza risultati, launcher con il tocco. Cerca due impostazioni, una con le Impostazioni chiuse e una con le Impostazioni aperte, e arriva ogni volta alla pagina giusta. Spegne, e la macchina virtuale si spegne davvero.

Lo scenario `ricerca`:

- `mario`, NOVA Pure: sopra a una finestra trova un'impostazione, accende Non disturbare, sceglie con le frecce, apre un'applicazione ed esce dopo la conferma;
- `anna`, NOVA Cosmic: ricerca senza risultati, chiusa con Esc e con la stessa scorciatoia, launcher con la sua, poi lente, risultato e conferma con il tocco;
- `luca`, NOVA Deep Blue con testo al 150%: molti risultati che scorrono, Invio premuto due volte che non spegne, poi spegnimento vero.

Lo scenario `ricerca-documenti`:

- `mario`, NOVA Pure: mostra un testo nella sua cartella, apre un'immagine e continua una ricerca in RustyFiles, in un'altra scheda;
- `anna`, NOVA Cosmic: apre una cartella con il tocco, poi quella con lo stesso nome di un'applicazione, che resta il primo risultato;
- `luca`, NOVA Deep Blue con testo al 150%: raggiunge i documenti in fondo a un elenco che scorre, e ne apre uno.

Lo scenario `schermo-intero`:

- `mario`, NOVA Pure con mouse e tastiera: porta una finestra a schermo intero con il pulsante verde, richiama dock e barra dai bordi, apre un menu, usa il dock con la tastiera, scrive, passa a un'altra finestra e torna indietro;
- `anna`, NOVA Deep Blue con dock laterale e testo al 150%: fa lo stesso con F11 e le dita, partendo da una finestra ingrandita.

Lo scenario `dock`:

- `mario`, NOVA Pure con il mouse: apre un'applicazione dall'elenco, riduce a icona due finestre e le riapre dalle miniature, poi apre il Cestino, ne sposta dentro un documento e vede cambiare l'icona. Trascina un'applicazione dall'elenco al dock, un'altra in un posto diverso, ne riporta fuori una e annulla con Esc;
- `anna`, NOVA Deep Blue con dock laterale e testo al 150%: fa le stesse cose con le dita e la tastiera. Tiene premuta un'icona dell'elenco e la trascina nel dock, poi ne toglie una. Da RustyFiles trascina una cartella sul Cestino e un'altra nel dock.

Lo scenario `notifiche`:

- `mario`, NOVA Pure: riceve una notifica mentre scrive, apre l'elenco, silenzia l'applicazione e accende Non disturbare. Un'applicazione senza permesso prova a inviarne una, e non arriva nulla;
- `anna`, NOVA Deep Blue: un'applicazione si interrompe, l'avviso lo segnala e la riapre. L'elenco si usa con la tastiera;
- sul disco restano le scelte, non le notifiche.

Lo scenario `controlli`, con una scheda di rete e una audio virtuali:

- `mario`, NOVA Pure: mentre il pannello è aperto il cavo viene scollegato e ricollegato, e la voce cambia. Abbassa il volume, lo silenzia e accende Non disturbare;
- `anna`, NOVA Deep Blue: con la sola tastiera ritrova quel volume e lo alza, poi riapre il pannello con il tocco e passa alle Impostazioni.

Lo scenario `primo-avvio`, con un'applicazione che chiede rete e microfono:

- `mario`, NOVA Pure: rimanda la domanda, poi concede la rete per sempre e il microfono fino all'uscita. Chiusa e riaperta, l'applicazione non chiede più nulla;
- `anna`, NOVA Deep Blue con testo al 150%: riceve le proprie domande e rifiuta, una volta con Invio e una con il tocco. L'applicazione si apre comunque;
- sul disco restano solo le scelte permanenti.

Lo scenario `suoni-scrivania` prova i [suoni](../audio/suoni-di-sistema.md#eventi-della-scrivania-e-dei-file) della scrivania e del Cestino.

Il tocco è provato con uno schermo tattile virtuale: su uno fisico restano da verificare comodità e precisione.

## Limiti attuali

- Si usa in QEMU, con [`cargo nova desktop`](../development/build-e-test.md#usare-nova-os). Su un computer vero non è ancora provata.
- La ricerca trova i documenti per nome, non per contenuto, e non guarda nei dischi esterni. Il launcher non li trova.
- Di un'impostazione ricerca e launcher aprono la pagina, senza evidenziare la voce.
- Ciò che si preme nell'istante prima che la ricerca compaia va alla finestra in uso.
- Le applicazioni non hanno categorie, perché i pacchetti non le dichiarano.
- Il Cestino si svuota solo da [RustyFiles](rustyfiles.md). Se lo cambia un altro programma, la sua icona nel dock si aggiorna entro un minuto.
- Dalle finestre si trascina nel dock solo da RustyFiles e RustyStore. Con la tastiera le applicazioni si aggiungono con la puntina del launcher o [Edit Mode](../design/NOVA_EDIT_MODE.md); una cartella si può aprire e togliere, non aggiungere.
- Dai Controlli rapidi la rete non si spegne, e il volume torna al massimo a ogni accensione. Luminosità, Bluetooth e batteria non sono ancora disponibili.
- Una versione nuova pronta per il riavvio è provata solo su Linux.
- Le notifiche non hanno pulsanti o immagini.
- Le applicazioni installate hanno la stessa icona, con la prima lettera del nome. Solo quelle del sistema ne hanno una propria.
- Riavvio e spegnimento sono provati solo in QEMU, non su un computer fisico.
- Con poco spazio, per esempio con il testo grande su uno schermo piccolo, la barra mostra l'ora senza la data.
- Se nel dock manca lo spazio restano fuori prima le finestre ridotte a icona, che si trovano nel menu Finestre, poi le applicazioni chiuse. Il menu mostra dodici finestre.
- La barra sta in alto o in basso, non di lato.
- Le anteprime dal dock non si spengono.
- Il dock si nasconde solo a schermo intero.
- L'ingrandimento delle icone del dock non si regola a parte: lo spegne solo chi riduce le animazioni. In 4K, su GhismoPC, richiede al massimo 4,4 ms per immagine.
- Con sei anteprime grandi aperte in 4K, se intanto una finestra cambia per intero, su GhismoPC un'immagine richiede di solito 17,0 ms, poco oltre i 16,7 necessari per 60 immagini al secondo. Quando il pannello compare ne bastano 11,7 ([misure](../decisions/0255-anteprime-dal-dock.md#anteprime-conservate)).
- Barra e dock stanno sempre sul primo schermo, e sono opachi.
