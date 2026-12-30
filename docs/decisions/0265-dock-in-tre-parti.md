# 0265 — Dock in tre parti

- **Stato:** Approvata la prima tappa; i dettagli sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor, con il piano, il 28 dicembre 2026, insieme alla seconda tappa. La terza richiede un'altra approvazione
- **Riferimenti:** [barra e dock](0102-barra-dock-e-ripartenza.md), [launcher](0103-launcher-e-uscita.md), [anteprime dal dock](0255-anteprime-dal-dock.md), [ingrandimento](0254-ingrandimento-del-dock.md)

## Contesto

Il dock mescolava applicazioni preferite e aperte. Le finestre ridotte a icona non si vedevano, il Cestino si raggiungeva solo da RustyFiles, e la prima icona apriva il launcher, lontano dal dock.

## Decisione

| Parte | Che cosa contiene |
|---|---|
| Prima | «Applicazioni» e le applicazioni fissate dall'utente |
| Seconda | Le applicazioni aperte che non sono fissate, poi le finestre ridotte a icona, in miniatura |
| Terza | Il Cestino |

Una linea separa le parti. La seconda non si vede se è vuota. Di lato l'ordine è lo stesso, dall'alto in basso.

| Tema | Scelta | Motivo |
|---|---|---|
| «Applicazioni» | Apre accanto al dock tutte le applicazioni installate, comprese quelle del sistema, in ordine alfabetico e con la ricerca | Si trova tutto senza conoscere i nomi |
| Launcher | Resta nella barra, con preferite, recenti e impostazioni | Risponde a un'altra esigenza |
| Miniature | Il vero contenuto della finestra, con l'icona dell'applicazione nell'angolo | Si riconosce la finestra, non solo il programma |
| Al passaggio del puntatore | Le miniature non crescono; mostrano il titolo | Ridisegnarle a ogni movimento costerebbe troppo |
| Clic su una miniatura | La finestra torna, e si mostra il suo desktop | Come dal menu Finestre |
| Finestre di altri desktop | Compaiono anche quelle | Ridurre a icona non deve nascondere |
| Ordine delle miniature | Quello di apertura | Non cambiano posto quando se ne usa un'altra |
| Se manca lo spazio | Escono prima le miniature usate meno di recente, poi le applicazioni fissate e chiuse, infine quelle aperte | Le finestre restano nel menu Finestre, le applicazioni nell'elenco |
| Cestino | Apre RustyFiles sul Cestino. L'icona cambia se contiene qualcosa, e cambia anche il nome letto dal lettore dello schermo | Lo stato non dipende dalla sola immagine |
| Svuotare il Cestino | Solo da RustyFiles, che chiede conferma | Dal dock basterebbe un clic sbagliato |

«Applicazioni» e il Cestino non si tolgono. Il Cestino manca soltanto se RustyFiles non è installato.

### Applicazioni fissate all'inizio

Un utente nuovo trova nel dock NOVA Browser, RustyFiles, RustyStore, RustyTerminal e Impostazioni, se sono installate. Restano anche quando sono chiuse, e ognuno le può togliere, aggiungere e riordinare. Chi ha già un proprio dock lo ritrova com'era: aggiungerle rimetterebbe quelle tolte di proposito. Fino al 30 dicembre 2026 erano solo RustyFiles e Impostazioni.

### Se il disco non risponde

La scrivania rilegge le applicazioni installate ogni minuto. Se una lettura non riesce conserva ciò che conosceva e riprova ogni cinque secondi. Prima considerava vuoto l'elenco: il 30 dicembre 2026, con il servizio dei file fermo, dal dock sono sparite le applicazioni e il Cestino.

## Chi disegna le miniature

Il servizio grafico, come nella [panoramica](0133-panoramica.md). La scrivania indica il posto con `ShowPreviews`, che ora vale anche per il dock, e non riceve il contenuto delle finestre.

Il servizio disegna sopra al dock, quindi coprirebbe l'icona nell'angolo. Ogni riquadro indica perciò un quadrato in basso a destra da lasciare libero (`Slot::corner`).

## Come si conosce lo stato del Cestino

La scrivania legge se la cartella `.cestino` dei documenti dell'utente contiene qualcosa: aveva già quel diritto. La guarda ogni due secondi mentre RustyFiles è aperto, altrimenti ogni minuto, e subito quando RustyFiles si apre o si chiude. Non ne legge i file.

Per aprirlo chiede al gestore delle applicazioni `OpenTrash`, che avvia RustyFiles sul Cestino. Se è già aperto, il gestore glielo indica e la sua finestra torna davanti.

## Costo

Tempo mediano per immagine del servizio grafico, su Linux nel contenitore di sviluppo, con uno schermo 3840×2160 al 200% e finestre di 3200×1800 pixel:

| Miniature | Dock ridisegnato per intero, come mentre le icone crescono | Finestra ridotta a icona che cambia per intero |
|---|---|---|
| Nessuna | 2,5 ms | meno di 0,1 ms |
| Una | 2,7 ms | 0,4 ms |
| Tre | 3,2 ms | 0,4 ms |
| Sei | 4,2 ms | 0,4 ms |

A 60 immagini al secondo il limite è 16,7 ms. Il massimo misurato è 4,5 ms. Su GhismoPC l'ingrandimento del dock richiede al massimo 4,4 ms.

## Alternative

- **Un'icona per ogni finestra ridotta, senza contenuto.** Più leggera, ma due finestre della stessa applicazione sarebbero uguali.
- **Togliere il launcher.** Contiene anche recenti, impostazioni e comandi di uscita.
- **Un servizio che avvisa quando cambia il Cestino.** Più pronto, ma un servizio in più per un'icona.

## Conseguenze

- Chi guarda lo schermo vede in piccolo il contenuto delle finestre ridotte a icona.
- Se un programma diverso da RustyFiles cambia il Cestino, l'icona si aggiorna entro un minuto.
- Se la scrivania si interrompe, le miniature spariscono con il dock e tornano con la nuova.

## Tappe seguenti

1. Approvata: applicazioni trascinate nel dock e fuori dal dock, nella [decisione 0266](0266-applicazioni-trascinate-nel-dock.md).
2. Approvata: trascinamento dalle finestre, nella [decisione 0267](0267-trascinare-dalle-finestre.md).

## Verifica

Su Linux, prove di `nova-desktop`, `nova-window-manager`, `nova-compositor` e `rusty-files`. In QEMU lo scenario `dock` confronta ogni punto dello schermo, con il dock in basso in NOVA Pure usato con il mouse e con quello laterale in NOVA Deep Blue, con testo al 150%, usato con dita e tastiera. Il 28 dicembre 2026 Il Señor ha provato questa tappa sul proprio computer, in una macchina virtuale, e l'ha confermata.
