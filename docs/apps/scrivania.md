# Scrivania

La barra superiore, il dock, il launcher e i menu. Le scelte e i motivi sono nelle decisioni [0102](../decisions/0102-barra-dock-e-ripartenza.md) e [0103](../decisions/0103-launcher-e-uscita.md).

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
| Barra | Applicazioni, menu Finestre, ora, menu dell'utente |
| Dock | Launcher, applicazioni preferite e altre applicazioni aperte, con un segno sotto queste ultime e il nome quando si indicano. In basso o a sinistra, secondo le [preferenze](../services/preferenze.md) o il tema |
| Launcher | Ricerca, applicazioni preferite, recenti e installate, uscita |
| Menu Finestre | Finestre aperte, dall'ultima usata: sceglierne una la porta davanti |
| Menu dell'utente | [Impostazioni](impostazioni.md), uscita, riavvio e spegnimento |

Un'applicazione già aperta torna davanti. Se è già in uso si passa alla sua finestra successiva. Se non si avvia, un avviso dice perché.

## Launcher

![Il launcher nei temi NOVA Pure e NOVA Deep Blue: campo di ricerca, applicazioni preferite e recenti, elenco completo, uscita, riavvio e spegnimento](../design/prototipo/nova-os-launcher.jpg)

*Schermate reali in QEMU, affiancate. Le due applicazioni sono di prova.*

Si scrive subito: la ricerca guarda nome e descrizione, senza badare ad accenti e maiuscole, e Invio apre il primo risultato. Resta nel computer: non usa la rete.

La puntina accanto a un'applicazione la aggiunge al dock o la toglie. Le preferite sono al massimo dodici, le recenti sei; «Cancella recenti» le dimentica. Ogni utente ritrova le proprie dopo il riavvio. Le conserva il [servizio delle preferenze](../services/preferenze.md#applicazioni-preferite-e-recenti), e le conosce solo la scrivania.

## Uscita

Prima di uscire, riavviare o spegnere, la scrivania chiede a ogni finestra di chiudersi, così un'applicazione può proporre di salvare. Se dopo cinque secondi qualcuna è ancora aperta, l'utente vede quali e sceglie se annullare o continuare comunque.

## Tastiera

| Tasti | Effetto |
|---|---|
| Sistema+Spazio | Apre il launcher |
| Sistema+B | Passa alla barra |
| Sistema+T | Passa al dock |
| Sistema+I | Apre le Impostazioni |
| Tab, frecce | Cambia elemento |
| Invio, Spazio | Usa l'elemento |
| Esc | Chiude il menu, o torna alla finestra |

Ogni elemento dichiara ruolo, nome e stato, per il futuro lettore schermo.

## Superfici della scrivania

Il gestore delle applicazioni concede un diritto, `is_desktop`, al solo programma che avvia come scrivania. Con quello può:

| Richiesta | Effetto |
|---|---|
| `OpenPanel` | Superficie senza cornice, anche trasparente, sopra a ogni finestra: in alto, in basso, a sinistra o come menu |
| `Reserve` | Spazio che le finestre ingrandite lasciano libero, al massimo un quarto di ogni lato |
| `Activate` | Porta davanti una finestra |
| `AskToClose` | Chiede a una finestra di chiudersi, come il suo pulsante |
| `TakeKeyboard`, `ReturnKeyboard` | Prende la tastiera per una propria superficie, e la rende |

Riceve inoltre titolo, applicazione e uso di ogni finestra, mai il contenuto. Un'applicazione che chiede una superficie fissa riceve un rifiuto; se tenta le altre richieste viene scollegata.

## Se si interrompe

Le finestre restano aperte e utilizzabili, e quelle ingrandite non si spostano. Il gestore riavvia la scrivania dopo 250 ms, poi con attese doppie se si interrompe di nuovo. La nuova ritrova applicazioni e finestre. Dopo sei riavvii ravvicinati la sessione finisce; un minuto senza interruzioni azzera il conto.

Se si interrompe il servizio grafico, la scrivania riapre le proprie superfici insieme alle altre finestre.

## Prove

Su Linux: avvio e ritorno delle applicazioni, menu, tastiera, posto del dock, troppe applicazioni, testo al 200%, ruoli e nomi; nel gestore delle finestre, ordine delle superfici, spazio riservato, diritti e limiti.

In QEMU, scenario `scrivania`, con la vera sessione. `cargo nova` confronta ogni punto dello schermo con l'immagine disegnata su Linux dallo stesso codice:

- `mario`, NOVA Pure: applicazioni avviate con mouse e tocco, menu e dock usati con la sola tastiera, finestra ingrandita. Il titolo «guasto» interrompe la scrivania cinque volte di seguito: nel frattempo si continua a scrivere nella finestra, poi barra e dock tornano;
- `anna`, NOVA Cosmic: dock laterale, finestra ingrandita accanto, uscita con la sola tastiera;
- `luca`, NOVA Deep Blue con testo al 150%: menu chiuso premendo altrove;
- un'applicazione che chiede una superficie fissa viene rifiutata.

Lo scenario `launcher` continua con lo stesso metodo:

- `mario`, NOVA Pure: aggiunge un'applicazione al dock, ne cerca un'altra e scrive un testo che la fa rifiutare di chiudersi. Riavvia, annulla, poi riavvia comunque. Dopo il vero riavvio della macchina virtuale ritrova dock e recenti, ed esce mentre un'applicazione si chiude da sé;
- `anna`, NOVA Deep Blue con testo al 150%: launcher con la tastiera, ricerca senza risultati, launcher con il tocco. Spegne, e la macchina virtuale si spegne davvero.

Il tocco è provato con uno schermo tattile virtuale: su uno fisico restano da verificare comodità e precisione.

## Limiti attuali

- Si avvia solo nelle prove: manca la schermata di accesso, prevista con la tappa 13.9.
- Il launcher cerca solo applicazioni: le singole impostazioni si cercano nelle Impostazioni, i documenti arrivano con RustyFiles. Le applicazioni non hanno categorie, perché i pacchetti non le dichiarano.
- Il cestino arriva con RustyFiles, tappa 13.6; notifiche e Controlli rapidi con la 13.7.
- Le applicazioni installate hanno la stessa icona, con la prima lettera del nome. Solo quelle del sistema ne hanno una propria.
- L'ordine delle preferite è quello di aggiunta.
- Riavvio e spegnimento sono provati solo in QEMU, non su un computer fisico.
- L'ora è quella del computer, senza fuso orario né data.
- Il dock laterale mostra al massimo sette applicazioni oltre al launcher e il menu dodici finestre.
- Barra e dock stanno sempre sul primo schermo, e sono opachi.
