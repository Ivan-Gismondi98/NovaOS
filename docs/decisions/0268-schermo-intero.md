# 0268 — Finestre a schermo intero

- **Stato:** Richiesta da Il Señor; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Richiesta da:** Il Señor, il 29 dicembre 2026
- **Riferimenti:** [pulsanti delle finestre](0270-pulsanti-delle-finestre.md), [finestre affiancate](0136-finestre-affiancate.md), [Finestre](../display/finestre.md#schermo-intero)

## Contesto

Una finestra ingrandita lasciava sempre lo spazio di barra e dock. Leggendo una pagina in NOVA Browser il dock restava in vista e lo schermo non si poteva usare tutto. La richiesta: il dock sparisce, e torna solo avvicinandosi e restando fermi quattro secondi, oppure come in macOS.

## Decisione

Vale la seconda proposta: ciò che è nascosto torna appena il puntatore tocca il bordo. Quattro secondi a ogni uso del dock sarebbero lunghi.

| Tema | Scelta | Motivo |
|---|---|---|
| Pulsante verde e F11 | La finestra occupa tutto lo schermo; di nuovo, e torna com'era: libera, ingrandita o affiancata | È ciò che ci si aspetta da quel pulsante, e F11 è la scorciatoia più diffusa |
| Doppio clic sul titolo, Sistema+Su, trascinare in alto | Ingrandiscono come prima, lasciando barra e dock | Le due cose servono in momenti diversi |
| Bordo in alto | Scendono barra e titolo, e la finestra si abbassa per far loro posto | Nulla resta coperto, e i pulsanti sono raggiungibili |
| Bordo del dock, in basso o di lato | Compare il dock, sopra alla finestra | Spostare tutto per un'icona distrarrebbe |
| Quando si nascondono | Allontanandosi di 16 punti. Restano finché un menu o le anteprime sono aperti | Un piccolo movimento non deve farli sparire |
| Dita | Un tocco entro 12 punti dal bordo li richiama, e l'applicazione non lo riceve. Un tocco altrove li nasconde quando il dito si alza | Il contenuto non si sposta mentre lo si tocca |
| Tastiera | Sistema+B e Sistema+T li mostrano finché li si usa | Chi non usa il mouse li raggiunge come sempre |
| Selezionare o disegnare fino al bordo | Non richiama nulla | Il pulsante premuto appartiene all'applicazione |
| Trascinare un file fino al dock | Lo richiama | Altrimenti dallo schermo intero non ci si arriverebbe |
| Un'altra finestra davanti | Barra e dock tornano | Lo schermo intero riguarda solo la finestra che si usa |
| Altri schermi | Si nasconde solo il titolo | Barra e dock stanno sul primo |

La finestra non cambia dimensioni quando barra e titolo tornano: il programma non deve ridisegnarla. Notifiche e schermata di blocco si vedono come sempre. «Schermo intero» si può assegnare anche a un'altra scorciatoia, a un gesto o a un clic sul titolo.

## Sicurezza

Decide tutto il servizio grafico. Un'applicazione non può chiedere lo schermo intero, né impedire di uscirne: non può quindi imitare barra, dock o schermata di accesso di sua iniziativa. Un sito in NOVA Browser nemmeno.

## Alternative

- **Quattro secondi fermi vicino al bordo.** Evita i richiami per errore, ma rallenta ogni uso del dock.
- **Nascondere il dock anche senza schermo intero.** È una preferenza diversa, che si può aggiungere.
- **Un desktop virtuale per ogni finestra a schermo intero**, come in macOS. Cambierebbe anche il modo di passare da una finestra all'altra.
- **Titolo sopra al contenuto.** Coprirebbe proprio le schede e i comandi in alto.

## Conseguenze

- Il pulsante verde non ingrandisce più: per quello restano il doppio clic e Sistema+Su. Un riquadro che offra entrambe le scelte resta possibile.
- Il lettore dello schermo dice «Schermo intero» o «Esci da schermo intero».
- Un video in una pagina non può ancora occupare da solo lo schermo.
- Nessuna modifica al kernel o al protocollo, e nessuna libreria nuova.

## Tempi

In 4K, su Linux nel contenitore di sviluppo, in millisecondi:

| Immagine | Prima della correzione | Ora |
|---|---:|---:|
| Barra e dock che svaniscono insieme | 19,3 | 1,4 |
| Dock che torna o si nasconde | 1,1 | 1,1 |
| Barra e titolo che scendono | 3,4 | 3,3 |

A 60 immagini al secondo il limite è 16,7 ms. Per la dissolvenza si conservava una sola zona, che da barra a dock comprendeva tutto lo schermo: ora le zone lontane restano separate. La prima immagine di ogni passaggio ridisegna la finestra intera, da 13 a 20 ms, come quando la si ingrandisce. Restano da misurare su GhismoPC.

## Verifica

Su Linux, prove di `nova-window-manager`: bordi, margini, ritorno, altre finestre, desktop, menu, tastiera, dita, selezione, file trascinato, secondo schermo e blocco, più 60.000 azioni a caso. In QEMU, scenario `schermo-intero`, punto per punto: `mario` con mouse e tastiera e il dock in basso, `anna` con le dita, il dock di lato e il testo al 150%.
