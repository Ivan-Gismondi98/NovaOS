# NOVA Browser

La finestra con cui si guardano i siti. È la quarta tappa della [decisione 0229](../decisions/0229-servo-in-nova-os.md): **è una versione di prova, non ancora per l'uso quotidiano**. Le scelte sono nelle decisioni [0237](../decisions/0237-finestra-di-nova-browser.md), [0238](../decisions/0238-siti-veri.md), [0239](../decisions/0239-memoria-e-resa-di-nova-browser.md), [0300](../decisions/0300-schede-e-impostazioni-del-browser.md) e [0301](../decisions/0301-resa-dei-siti.md), il programma che disegna le pagine in [Motore](motore.md).

![NOVA Browser in NOVA OS: un modulo con il menu aperto, e la stessa pagina con un altro tema e ingrandita](../design/prototipo/nova-os-browser.jpg)

*Schermate reali in QEMU, affiancate.*

![Un sito vero aperto in NOVA OS, e un sito con il certificato scaduto che non si apre](../design/prototipo/nova-os-siti.jpg)

*A sinistra un sito vero, a destra uno simulato. In QEMU.*

## Uso

Alla prima apertura NOVA OS chiede se il browser può usare la rete. La pagina iniziale si apre subito, mentre il motore si prepara. Nel campo in alto si scrive un indirizzo, oppure che cosa cercare. Ci sono anche tre pagine di prova, che funzionano senza rete.

| Azione | Con il mouse o le dita | Con la tastiera |
|---|---|---|
| Scrivere un indirizzo | Campo in alto | Ctrl+L, poi Invio |
| Indietro e avanti | Prime due frecce | Alt+Sinistra e Alt+Destra |
| Ricaricare o interrompere | Terzo pulsante | F5, Esc |
| Scorrere | Rotellina, o un dito sulla pagina | Frecce, Pag su e Pag giù |
| Copiare e incollare, anche nei riquadri in cui si scrivono i messaggi | | Ctrl+C, Ctrl+X e Ctrl+V |
| Aprire e chiudere una scheda | «Nuova scheda», e la croce accanto al titolo | Ctrl+T e Ctrl+W |
| Cambiare scheda | Clic sul titolo | Ctrl+Tab e Ctrl+Maiusc+Tab, oppure Ctrl+Pag giù e Ctrl+Pag su |
| Aggiungere la pagina ai preferiti, o toglierla | Stella accanto all'indirizzo | Ctrl+D |
| Andare a una scheda | | Ctrl+1 … Ctrl+8, Ctrl+9 per l'ultima |
| Aprire la cronologia | «Cronologia», nella pagina iniziale | Ctrl+H |
| Aprire le impostazioni del browser | Ingranaggio nella barra | |

- **Un indirizzo** si apre in https. Accanto compare un lucchetto con «Cifrata».
- **Con `http://`** la pagina si apre in chiaro, e al posto del lucchetto c'è «Non sicura»: chi sta lungo la strada può leggerla e cambiarla.
- **Altre parole** si cercano con il motore scelto nelle [impostazioni](#impostazioni), che le riceve solo quando premi Invio. All'inizio è DuckDuckGo.
- **«Cancella i dati dei siti»**, nella pagina iniziale, toglie i cookie, anche dal disco, e riparte con un motore nuovo. Per scegliere che cosa eliminare, o per quale sito, ci sono le impostazioni.
- **Se il motore si interrompe** o non risponde, al posto della pagina c'è «Riapri», che ne avvia un altro. Le altre applicazioni non se ne accorgono.
- **Se la memoria non basta** il browser non si apre e spiega perché: servono 700 MiB liberi per la sessione. Le prove usano un computer con 2 GB. Il motore può arrivare a 2,5 GiB, se il computer ne ha: per i siti più pesanti conviene averne almeno 8 in tutto.

### Schede

Le schede sono al massimo 32. Quella in uso è l'unica che si disegna; le altre continuano a caricare. Un collegamento che chiede un'altra finestra apre una scheda accanto. Una pagina può farlo da sola solo subito dopo un tuo clic. Chiudendo l'ultima scheda si chiude la finestra. Se il motore si interrompe, le schede restano al loro posto con i propri indirizzi.

### Preferiti

I preferiti sono nella pagina iniziale, che è anche quella di ogni nuova scheda: un clic li apre, il cestino li toglie. Sono al massimo 100 e restano dopo la chiusura, solo per il tuo utente. Dall'indirizzo si toglie l'eventuale nome con la password. Scelte e limiti: [decisione 0303](../decisions/0303-preferiti.md).

### Cronologia

![Cronologia di NOVA Browser, con le pagine visitate oggi](../design/prototipo/nova-os-browser-cronologia.jpg)

*Schermata di riferimento della prova in QEMU, che la confronta punto per punto. Le pagine sono di prova.*

Ctrl+H mostra le pagine visitate negli ultimi 30 giorni, dalla più recente. Si cercano per titolo o indirizzo, e un clic le riapre. Accanto a ognuna, la croce elimina quella visita e il cestino tutte quelle allo stesso sito; in fondo si elimina un periodo, o tutto. La cronologia è cifrata sul disco e gli altri utenti non la vedono. Con «Ricorda le pagine che visito» si spegne, e ciò che c'era si elimina. Scelte e limiti: [decisione 0352](../decisions/0352-cronologia-del-browser.md).

### Web Shield

![Web Shield dice quante richieste ha fermato, e un sito con un nome quasi uguale a un altro](../design/prototipo/nova-os-web-shield.jpg)

*Schermate reali in QEMU, affiancate. I siti sono di prova.*

Lo scudo accanto all'indirizzo dice quante richieste ad altri siti ha fermato la pagina, e a chi erano dirette. Da lì si spegne per il sito che si vede, se una parte manca: la pagina si ricarica. Nelle impostazioni si sceglie la modalità:

- **Equilibrata**, quella iniziale: pubblicità e statistiche di altri siti.
- **Severa:** anche social network e servizi che caricano programmi di altri. Alcune pagine possono perdere qualche parte.
- **Personalizzata:** un interruttore per genere.

Il browser avvisa anche se il nome di un sito somiglia a quello di uno che conosci o di un'azienda molto imitata, se una pagina non cifrata chiede una password, e se un file è un programma o finge di non esserlo. Un nome sospetto si può aprire comunque, e la scelta resta.

**Non riconosce ogni tracciatore né ogni truffa.** Decide tutto il computer: nessun indirizzo si invia. Scelte e limiti: [decisione 0370](../decisions/0370-web-shield.md).

### Password di RustyVault

![Una pagina di accesso con la password scelta in RustyVault, e il riquadro per metterla nel campo](../design/prototipo/nova-os-browser-password.jpg)

*Schermate reali in QEMU, affiancate. Sito e password sono di prova.*

La chiave accanto all'indirizzo apre una finestra di sistema con le voci di [RustyVault](../apps/rustyvault.md#usare-una-password-in-nova-browser) per il sito della pagina, dopo la password principale. Il browser riceve solo quella scelta, e la mette nel campo che clicchi tu. Scelte e limiti: [decisione 0359](../decisions/0359-password-di-rustyvault-nel-browser.md).

### Scaricare un file

![Un sito dà un file, e la finestra di sistema chiede dove salvarlo](../design/prototipo/nova-os-browser-file.jpg)

*Schermate reali in QEMU, affiancate.*

Quando un sito dà un file invece di una pagina, il browser dice quale sito, il nome e la grandezza, e chiede se scaricarlo. Mentre arriva si continua a usare la pagina: il riquadro in basso a destra mostra a che punto è e permette di fermarlo. Alla fine si sceglie dove salvarlo, con la stessa finestra delle altre applicazioni. Un file alla volta, fino a 64 MB. Scelte e limiti: [decisione 0304](../decisions/0304-scaricare-i-file.md).

### Ingrandire una pagina

Ctrl e + ingrandisce la pagina, Ctrl e − la rimpicciolisce, Ctrl e 0 la riporta com'era. Il valore vale per la scheda e compare nella barra: premerlo lo annulla. Nelle impostazioni si sceglie la grandezza di tutte le pagine, che resta anche dopo la chiusura.

### Cercare nella pagina

![La parola «finestra» cercata in una pagina](../design/prototipo/nova-os-browser-cerca.jpg)

*Schermata di riferimento della prova in QEMU, che la confronta punto per punto.*

Ctrl+F apre un riquadro in alto a destra. Mentre si scrive, la pagina va al primo risultato e il riquadro dice quanti sono. Invio e F3 passano al successivo, Maiusc+F3 al precedente, Esc chiude. Maiuscole, spazi e a capo non contano, gli accenti sì.

### Impostazioni

![Impostazioni di NOVA Browser, e l'avviso di un sito](../design/prototipo/nova-os-browser-impostazioni.jpg)

*Schermate reali in QEMU, affiancate.*

- **Motore di ricerca:** DuckDuckGo, Google, Bing, Brave Search, Startpage, Ecosia o Qwant. Vale da subito, e resta per la volta successiva.
- **Lingua e schermo:** se un sito non sceglie una lingua, date e numeri sono in italiano. Alla domanda su quanto è grande lo schermo, il browser risponde con la misura della pagina: quella vera aiuterebbe i siti a riconoscere il computer.
- **Ora dei siti:** le pagine usano il fuso orario scelto nelle Impostazioni. Se lo cambi, il browser lo usa dalla prossima apertura.
- **Restare nei siti:** i cookie con una scadenza restano dopo la chiusura, cifrati sul disco. Quelli senza finiscono con la finestra: molti siti danno una scadenza all'accesso solo se scegli «Ricordami». Si può spegnere, e allora si eliminano subito dal disco: vedere la [decisione 0309](../decisions/0309-conservare-i-cookie.md).
- **Separazione dei siti:** ogni sito ha un motore isolato suo, che non riceve pagine e cookie degli altri. Il numero dipende dalla memoria, fino a cinque; con poca memoria ce n'è uno. Si può spegnere se un sito non funziona, e vale dall'apertura seguente: vedere la [decisione 0371](../decisions/0371-un-motore-per-ogni-sito.md).
- **Dati dei siti:** cookie, dati salvati dalle pagine e copie di pagine e immagini (cache), ciascuno con il suo interruttore. Si eliminano per tutti i siti o per uno solo dell'elenco, senza chiudere le schede. Le copie si eliminano solo tutte insieme.
- **Notifiche:** i siti che hai accettato o rifiutato. Da qui si cambia idea.

### Audio e video

Il browser riproduce i video VP9 e i suoni Opus, Vorbis, FLAC, MP3 e WAV, in file WebM, MP4 e Ogg. Sono formati che si usano senza pagare licenze: H.264 e AAC, che le richiedono, restano esclusi. Si può mettere in pausa, saltare a un altro punto e riascoltare, con i comandi della pagina o, se li chiede al browser, con pausa, barra del tempo e volume disegnati da questo.

Un video con il suono parte solo dopo un tuo clic o un tasto nella pagina. Il suono segue il volume del sistema.

Molti siti, tra cui YouTube, non danno un file: la pagina consegna il film a tratti e sceglie la qualità secondo la rete. Il browser accetta VP9, Opus e Vorbis in WebM, e VP9 e Opus in MP4, fino a 1920x1080 a 30 immagini al secondo o 1280x720 a 60. Se un tratto tarda, il film attende e riprende da dov'era. Mentre un film va, ogni 20 secondi il registro dice quante immagini ha mostrato, senza dire quale sia. Scelte e limiti: decisioni [0324](../decisions/0324-audio-e-video.md) e [0325](../decisions/0325-film-a-tratti.md).

### Notifiche dei siti

Un sito può chiedere di avvisarti solo da una connessione cifrata e subito dopo un tuo clic o un tasto. La domanda la fa il browser, con il nome del sito, e la risposta vale finché non la cambi nelle impostazioni. L'avviso compare come quelli delle altre applicazioni, con il nome del sito davanti al titolo, e resta nell'elenco delle notifiche. **Arriva solo finché la pagina è aperta.** NOVA OS può togliere le notifiche a tutto il browser, nelle Impostazioni di sistema.

### Permessi di un sito

Il pulsante con i cursori, accanto all'indirizzo, dice che cosa può fare il sito che vedi: farsi sentire, aprire altre schede, darti file, ricordare chi sei dopo la chiusura, mostrare notifiche. Il divieto vale per tutto il sito, subito e anche le volte successive. Se la pagina prova lo stesso ad aprire una scheda o a darti un file, il pulsante lo dice.

Le impostazioni elencano i siti con dei limiti, e da lì si tolgono. Scelte e limiti: [decisione 0372](../decisions/0372-permessi-per-sito.md).

### Quando un sito non si apre

Ogni avviso dice che cosa è successo e permette di riprovare o tornare indietro.

| Avviso | Perché |
|---|---|
| La connessione non è sicura | Il certificato è scaduto, di un altro sito, senza qualcuno che garantisca, o alterato; revocato da chi garantiva, oppure il sito usa solo cifrature vecchie. **Non si può continuare lo stesso** |
| Questo sito non esiste | Nessuno conosce il nome |
| Il sito non risponde, Il sito non accetta la connessione | Il server è spento, troppo occupato o rifiuta |
| Il computer non è collegato a Internet | Cavo staccato o rete senza indirizzo. Lo si scopre in pochi secondi, anche a pagina già richiesta |
| NOVA Browser non può usare Internet | Manca il permesso, che si dà nelle Impostazioni |
| Questo indirizzo è nella tua rete | È il router, un dispositivo di casa o questo computer |

## Che cosa può fare il programma

Il browser chiede di usare la rete e dichiara che può mostrare notifiche. Non vede i documenti: conserva soltanto, in una cartella sua, il motore di ricerca e i siti accettati o rifiutati per le notifiche, le scelte di Web Shield, i preferiti, i cookie e la cronologia. Il motore ha ancora meno: i file del proprio pacchetto e una cartella temporanea. **La rete non l'ha**: chiede ogni connessione al browser, che la apre, la cifra e controlla con chi parla. Un motore ingannato da una pagina non può quindi raggiungere la rete di casa, né far passare per sicuro un sito che non lo è.

- Un sito non legge i dati di un altro, a meno che quello lo permetta.
- Se i [nomi cifrati](../network/servizio-di-rete.md#nomi-cifrati) sono accesi e il sito lo permette, chi gestisce la rete [non ne legge il nome](../network/connessioni-cifrate.md#nome-del-sito-nascosto). Vede ancora l'indirizzo del server.
- I cookie valgono solo per il sito nella barra dell'indirizzo. Un inserzionista presente su più siti non li riceve e non ne può salvare.
- La pagina riceve un riquadro sotto la barra e non può disegnare altrove.
- Menu, avvisi e domande di una pagina li disegna il browser, che scrive sopra chi li chiede. Dal secondo in poi si possono fermare.
- La pagina non legge gli appunti: riceve un testo solo quando lo incolli.
- I dati delle pagine restano in memoria e spariscono con la finestra.
- I cookie e la cronologia sul disco sono cifrati con una chiave che sta tra i [segreti dell'utente](../services/segreti.md). Se i segreti non sono aperti, non si conservano.
- Allo stesso modo si conservano i programmi con cui il motore disegna, preparati prima che apra una pagina. La prima volta servono alcuni secondi. Vedere la [decisione 0313](../decisions/0313-programmi-per-disegnare.md).

Un'applicazione può avviare un motore solo se il suo [manifesto](../apps/pacchetti.md#manifesto) contiene `motore = sì`, e solo quello del proprio pacchetto. Per le altre il programma che lo esegue non esiste. RustyStore e le Impostazioni lo indicano nella riga «Pagine web».

## Provarlo

```sh
cargo nova engine --test
cargo nova run --scenario browser --timeout 420
cargo nova run --scenario browser-siti --timeout 420
cargo nova run --scenario browser-video --timeout 420
cargo nova run --scenario browser-password --timeout 420
cargo nova run --scenario browser-veri --timeout 420
```

Il primo comando prepara `target/nova/motore/nova-browser.nova`: vedere [Preparare il pacchetto](motore.md#preparare-il-pacchetto).

| Prova | Dove |
|---|---|
| Pagina iniziale prima del motore; collegamenti, testo, menu, domande, invio di un modulo, indietro, avanti, ricarica; copia e incolla; metà schermo, rotellina, dito, schermo intero | Scenario `browser`, utente `mario` |
| Dito, tema scuro e ingrandimento al 150% | Scenario `browser`, utente `anna` |
| Permesso di usare la rete negato, poi un sito, delle parole e un collegamento esterno: un avviso lo spiega, e nei pacchetti usciti dalla scheda di rete non c'è alcun loro nome | Scenario `browser` |
| Cronologia: ricerca, chiusura e riapertura, eliminazione, scelta spenta, un altro utente, nessun indirizzo leggibile sul disco | Scenario `browser-cronologia` |
| Nome di un sito nascosto a chi osserva il cavo, sito che non lo permette e sito che ha smesso, con il motore finto | Scenario `browser-nome-nascosto` |
| Quattro siti di altri, su Internet: pagine aperte, fatte scorrere, collegamento seguito e ritorno | Scenario `browser-veri` |
| Password di RustyVault: messa nei campi di una pagina, non proposta a un altro sito, illeggibile sul disco | Scenario `browser-password` |
| Siti cifrati, anche con TLS 1.2, con immagini, stili, programmi e reindirizzamenti; sito in chiaro | Scenario `browser-siti` |
| Accesso con un modulo, che un altro utente non trova e che finisce con la finestra | Scenario `browser-siti` |
| Un certificato revocato e uno no, dopo aver letto l'elenco dell'autorità | Scenario `browser-siti` |
| Sette certificati sbagliati e un sito con sole cifrature vecchie: non si aprono, e al sito non arriva alcuna richiesta | Scenario `browser-siti` |
| Un sito che legge i dati di un altro, che invia un modulo a suo nome, che mostra immagini di un inserzionista, che cerca il router | Scenario `browser-siti` |
| Tracciatore che non riceve nulla, finché l'utente non spegne lo scudo; nome quasi uguale a un altro | Scenario `browser-siti`, esempio `siti` |
| Schede aperte, scelte e chiuse, anche da una pagina e con la tastiera; la pagina di prima è rimasta com'era | Scenario `browser-siti` |
| Notifica di un sito, dopo la domanda; altro motore di ricerca; dati di tutti i siti eliminati, e l'accesso non c'è più | Scenario `browser-siti` |
| Un film che la pagina consegna a tratti: attende, riprende e cambia qualità. Poi un video con quattro colori e quattro note: le immagini si vedono, e il suono esce dalla scheda audio senza pause | Scenario `browser-video` |
| Video 720p a 30 immagini al secondo: differenza tra suono e immagini, pausa, salto, fine e ripartenza; i comandi del browser; file rovinato, mancante o in un formato escluso | Esempio `siti` |
| Testo cercato in una pagina | Scenario `browser`, esempio `siti` |
| Pagina ingrandita e riportata com'era | Scenario `browser` |
| Schermo che cresce, o si ruota, dopo l'avvio del motore: la pagina lo riempie | `browser/nova-browser`, prove |
| File dato da un sito: domanda, cartella scelta e contenuto riletto dal disco; un altro rifiutato | Scenario `browser-siti` |
| File interrotto, fermato, troppo grande o proposto di nuovo dopo un rifiuto; nomi pericolosi | `browser/nova-browser`, prove ed esempio `siti` |
| Dati eliminati per un sito solo, permesso negato o tolto, richiesta senza un clic, 32 schede | `browser/nova-browser`, prove ed esempio `siti` |
| Fogli di stile: solo quelli che il sito annuncia. Nome inesistente; richiesta rimasta senza risposta, ripetuta; risposta tagliata, senza fine o che non arriva; cavo staccato e ricollegato | Scenario `browser-siti` |
| Limiti delle connessioni, una HTTP/2 da sostituire, richieste a caso del motore, indirizzi di casa scritti in molti modi | `browser/nova-browser-network`, prove |
| Motore interrotto, che risponde a caso, che usa troppa memoria o manda un'immagine troppo grande, due volte ciascuno; motore che non risponde | Scenario `browser-guasti` |
| Un'altra applicazione non può avviare un motore | Scenario `browser-guasti` |
| Memoria insufficiente, con un'altra applicazione aperta | Scenario `browser-memoria` |
| Comportamento della finestra con un motore simulato | `browser/nova-browser/tests` |

In ogni scenario la finestra si usa con mouse, tastiera e tocco virtuali, e ogni immagine si confronta con quella che lo stesso programma produce su Linux. I siti di `browser-siti` sono in `network/nova-net-simulator`: rispondono da questo computer, e annotano ogni richiesta con i suoi cookie. **Alla fine l'elenco deve coincidere con quello ottenuto su Linux.** Il loro certificato è di un'autorità di prova, che solo il disco dello scenario contiene.

La stessa prova si ripete su Linux in pochi secondi, e con altri indirizzi alla fine apre siti veri attraverso `HTTPS_PROXY`:

```sh
cd graphics
cargo run -p nova-browser --example siti -- <percorso di nova-engine> <cartella per le immagini>
```

## Siti veri

### A ogni prova

Lo scenario `browser-veri` apre in NOVA OS, dentro QEMU, quattro siti di altri: hackage.haskell.org, nodejs.org, rubygems.org e archive.apache.org. Ne fa scorrere uno, segue un collegamento e torna indietro. Ogni schermata deve essere uguale, punto per punto, a quella che lo stesso motore ha disegnato su Linux pochi minuti prima.

- I certificati sono quelli dei siti, e NOVA Browser si fida solo delle autorità di sempre. L'orologio della macchina virtuale ha la data di oggi.
- La rete simulata consegna le connessioni all'intermediario di `HTTPS_PROXY`, che trasporta dati già cifrati.
- Le pagine sono state scelte perché cambiano poco e non chiedono nulla ad altri siti. **Non dicono come si vedono i siti più usati**, che da questa rete non si raggiungono: per quelli valgono le prove a mano qui sotto.
- Un sito che cambia aspetto tra le due visite fa fallire la prova: si ripete, e se non basta si sceglie un'altra pagina.

### A mano

Provati a mano il 28 dicembre 2026, con i loro certificati originali, in NOVA OS dentro QEMU e su Linux. In QEMU una modifica temporanea, non conservata, faceva uscire le connessioni dalla rete simulata, e il computer aveva 4 GB di memoria. L'esito è di chi ha guardato le immagini.

| Sito | In NOVA OS | Su Linux |
|---|---|---|
| hackage.haskell.org | Si vede bene | Si vede bene |
| metacpan.org | Si vede bene | Si vede bene |
| ubuntu.com | Si vede bene, con la domanda sui cookie | Si vede bene |
| rubygems.org | Si vede bene | Si vede bene |
| pub.dev | Si vede bene | Si vede bene |
| archive.apache.org | Si vede bene, con HTTP/1.1 | Si vede bene |
| nodejs.org | **Si usa, ma si vede male**: titolo in un riquadro scuro, righe del codice tutte con il numero 0, barra in alto vuota | Aperto, immagine non valutata |
| packagist.org | Rifiutato: il certificato era più recente dell'orologio della prova, fermo al 26 dicembre | Si vede bene |
| hex.pm | Senza stili: Servo li bloccava per errore, corretto con la decisione [0302](../decisions/0302-connessioni-dei-siti.md) | Come in NOVA OS |

- Gli altri siti non si sono potuti provare: la rete da cui si fanno le prove ne consente pochi. Mancano anche **DuckDuckGo**, di cui si è verificato solo che l'indirizzo della ricerca sia giusto, e i siti più usati.
- Nove siti di fila non hanno interrotto il motore.
- Un canale sempre aperto (WebSocket), senza cifratura, è stato provato su Linux con un programma temporaneo. Con la cifratura no.
- Lo [studio su Servo](studio-servo.md#siti-veri-su-linux) ne elenca altri, provati prima di questa finestra.

### Su un computer vero

Provati il 29 dicembre 2026 in NOVA OS dentro QEMU, sul computer del responsabile del progetto, con la sua connessione e uno dopo l'altro. Il motore non si è mai interrotto: prima della decisione [0239](../decisions/0239-memoria-e-resa-di-nova-browser.md) i primi quattro lo chiudevano.

| Sito | Esito |
|---|---|
| github.com | **Male:** testata e icone giuste, centro vuoto anche dopo 20 secondi |
| repubblica.it | Si vede bene; il riquadro sui cookie ha il bordo alto tagliato |
| reddit.com | **Male:** testi a posto, nessuna immagine |
| stackoverflow.com | **Non si entra:** resta sulla verifica di sicurezza di Cloudflare |
| amazon.it | Si vede bene |
| ansa.it | Si vede bene, senza il logo |
| it.wikipedia.org | Si apre, ma quattro icone in alto sono quadrati neri. Una volta la rete delle prove, che accettava 12 connessioni, lo ha rifiutato: ora ne accetta 64 |

### Con la decisione 0301

Provati di nuovo il 29 dicembre 2026 sullo stesso computer, con lo stesso motore eseguito direttamente su Linux e senza finestre: l'esito è di chi ha guardato le immagini. Sono dodici siti, aperti una volta ciascuno, più altri due in una seconda prova; il motore non si è mai interrotto.

| Sito | Esito |
|---|---|
| github.com | La pagina di un progetto si vede bene. **La pagina iniziale resta vuota al centro**, senza un errore che dica perché |
| reddit.com | Testi e immagini ci sono; **mancano le icone** per votare, commentare e condividere |
| ansa.it | Si vede bene, compresa la foto principale |
| repubblica.it | Riquadro sui cookie tagliato in alto, e pagina quasi vuota dietro finché non si risponde |
| corriere.it | Discreto: ci sono testata, icone e foto, con una larga fascia bianca |
| youtube.com | Si vede bene la domanda sui cookie; i video non sono stati provati |
| it.wikipedia.org, amazon.it, stackoverflow.com, duckduckgo.com, google.com | Si vedono bene |

Da questa prova vengono le correzioni della decisione [0302](../decisions/0302-connessioni-dei-siti.md) e quelle sugli attributi doppi delle icone, che su questi siti restano da provare.

### Con le decisioni 0302-0308

Provati ancora nella notte del 29 dicembre 2026, nello stesso modo e su più aperture.

| Sito | Esito |
|---|---|
| ansa.it | Si vede bene, foto e loghi compresi, in dieci aperture su dieci. **Tre icone piccole**, prese da un file, dalla terza apertura possono comparire diversi secondi dopo il resto |
| github.com | La pagina di un progetto si vede bene. **La pagina iniziale resta vuota al centro** |
| reddit.com | Si vede bene, icone comprese |
| repubblica.it | Il riquadro sui cookie resta tagliato: dipende dalle regole del sito |
| youtube.com | Dal 29 dicembre la ricerca mostra i risultati, con anteprime e icone. Dalla sera, su GhismoPC, vanno anche i video dentro a NOVA OS: tre, uno per più di 3 minuti, con suono continuo. Le immagini sono da 7 a 26 al secondo, secondo quanto è occupato il computer |
| taleteweb.it | Si vede bene. Una volta su sette non è arrivato un carattere del sito |
| corriere.it, youtube.com | Come prima |

### Prima e dopo la decisione 0301

![nodejs.org e crates.io, prima e dopo: compaiono logo, icone, titolo, disegni e numeri di riga](../design/prototipo/nova-os-resa.jpg)

*A sinistra prima, a destra dopo. Lo stesso browser su Linux, il 29 dicembre 2026.*

| Sito, su Linux | Prima | Dopo |
|---|---|---|
| ubuntu.com | Si vede bene, con i caratteri più pesanti del dovuto | Come in Chromium |
| nodejs.org | Senza logo, menu e icone; righe del codice tutte con il numero 0; titolo in un riquadro scuro | Si vede bene |
| huggingface.co | Senza icone | Si vede bene |
| crates.io | Quadrati al posto delle icone, senza il disegno in testata | Si vede bene, tranne la luna tagliata |
| rubygems.org | Senza alcune icone | Come prima: sono prese da un altro file |
| npmjs.com | Fermo sulla verifica di Cloudflare, che la rete delle prove non lascia raggiungere | Come prima, con l'elenco numerato giusto |

## Misure

28 dicembre 2026, finestra da 1000 × 680 punti, quattro processori emulati da QEMU: un computer vero è molto più veloce, ma non è ancora stato provato.

| Misura | NOVA OS in QEMU |
|---|---|
| Motore pronto, dopo l'apertura della finestra | 10-18 s |
| Prima pagina, a motore pronto | 10-25 s |
| Installazione del pacchetto, provata una volta | 106 s |
| Pagina successiva, compresi i controlli della prova | circa 5 s |
| Memoria del motore: prima pagina, poi 23 pagine | circa 440 MiB, poi 456 |
| Memoria più alta nello scenario `browser-siti` | 590 MiB |

Il tempo della prima pagina scritto nel registro a volte è troppo breve, perché conta un'immagine ancora vuota: questi valori vengono dalle prove in cui era corretto.

Il disegno senza scheda video occupa quasi tutto questo tempo, che cresce con la grandezza della finestra: vedere le [misure del motore](motore.md#misure).

## Limiti

- **La separazione tra siti non è completa.** Ogni sito ha il suo motore, ma i riquadri (`iframe`) di altri siti restano in quello della pagina, e un modulo inviato a un altro sito ci porta i cookie di quel sito. Con poca memoria il motore è uno solo. Vedere la [decisione 0371](../decisions/0371-un-motore-per-ogni-sito.md).
- **Un motore chiuso per fare posto** perde il testo scritto a metà e i suoni in sottofondo delle sue pagine, che si ricaricano quando servono.
- **Un certificato revocato si riconosce solo se l'elenco dell'autorità arriva entro 3 secondi.** Altrimenti il sito si apre lo stesso: vedere la [decisione 0401](../decisions/0401-certificati-revocati.md). Con le autorità vere non è stato provato.
- Al massimo 28 connessioni insieme: le altre attendono.
- Tornando indietro di più di due pagine, il sito le deve mandare di nuovo. Se una non risponde, premere ancora Indietro la chiede da capo: per superarla si attende l'avviso, oppure si apre un'altra scheda. Una pagina ottenuta con un modulo può inviare di nuovo il modulo, senza chiederlo.
- Una pagina che non smette mai di crescere finisce la memoria del motore, che si chiude: al suo posto c'è «Riapri».
- Una maschera (`mask-image`) vale solo per un colore pieno dietro a una sola immagine, cioè per le icone; negli altri casi il contenuto si vede intero.
- Il testo sfumato (`background-clip: text`) è disegnato a strisce sottili, e con le sfumature rotonde ha un colore solo. Con un'immagine come sfondo resta invisibile.
- I puntini di un testo che non ci sta (`text-overflow: ellipsis`) compaiono solo nelle scritture da sinistra a destra.
- Le regole CSS con `@container` e le colonne di testo non valgono. Manca la grafica 3D delle pagine: vedere la [decisione 0308](../decisions/0308-funzioni-mancanti.md). WebAssembly c'è, ma con un interprete: i programmi pesanti vanno a rilento. Vedere la [decisione 0329](../decisions/0329-webassembly.md).
- Una voce aggiunta in mezzo a un elenco numerato non corregge i numeri di quelle seguenti.
- Alcuni siti si vedono male, o rifiutano un browser che non conoscono: vedere [Siti veri](#siti-veri).
- Il permesso si chiede all'apertura, non al primo sito.
- Una sola finestra. Una scheda non si sposta e non si stacca. I preferiti non hanno cartelle e non si riordinano. Mancano una finestra che non ricordi nulla e la stampa.
- Non si scaricano i file preparati da una pagina con JavaScript, né quelli oltre i 64 MB. Nulla controlla se un file è dannoso: l'avviso sui programmi guarda solo il nome.
- Interrompere il caricamento di una pagina ferma anche quello delle altre schede.
- Una pagina che chiede le notifiche senza un clic riceve un rifiuto, e deve essere ricaricata per chiederle di nuovo. L'immagine di una notifica non si vede.
- Il sito che chiede le notifiche da un riquadro dentro a un'altra pagina usa il permesso di quella pagina.
- Nell'elenco dei dati mancano i siti aperti con un numero al posto del nome. IndexedDB, un archivio usato da alcune pagine, non è compreso: sparisce con la finestra.
- Il lettore dello schermo legge la barra, gli avvisi e le domande, non il contenuto della pagina.
- Cinese, giapponese e coreano si possono vedere, se il carattere c'è, ma non comporre.
- Una pagina che impiega più di 60 secondi si considera bloccata.
- Con lo schermo ingrandito al 150% Servo non disegna la sottolineatura dei collegamenti.
- Valgono anche i [limiti del motore](motore.md#limiti).
