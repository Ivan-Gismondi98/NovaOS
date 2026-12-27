# Scrivania

La barra superiore, il dock e i loro menu. Le scelte e i motivi sono nella [decisione 0102](../decisions/0102-barra-dock-e-ripartenza.md).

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
| Barra | Menu Finestre, ora, menu dell'utente |
| Dock | Applicazioni installate, con un segno sotto quelle aperte. In basso o a sinistra, secondo le [preferenze](../services/preferenze.md) o il tema |
| Menu Finestre | Finestre aperte, dall'ultima usata: sceglierne una la porta davanti |
| Menu dell'utente | Uscita, che chiude anche le applicazioni aperte |

Un'applicazione già aperta torna davanti. Se è già in uso si passa alla sua finestra successiva. Se non si avvia, un avviso dice perché.

## Tastiera

| Tasti | Effetto |
|---|---|
| Sistema+B | Passa alla barra |
| Sistema+T | Passa al dock |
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

Il tocco è provato con uno schermo tattile virtuale: su uno fisico restano da verificare comodità e precisione.

## Limiti attuali

- Si avvia solo nelle prove: manca la schermata di accesso, prevista con la tappa 13.9.
- Launcher, ricerca, preferite, cestino e arresto del computer arrivano con la tappa 13.4; notifiche e Controlli rapidi con la 13.7.
- Le icone sono tutte uguali, con la prima lettera del nome, e il nome non compare passandoci sopra.
- L'ora è quella del computer, senza fuso orario né data.
- Il dock laterale mostra al massimo otto applicazioni e il menu dodici finestre.
- Barra e dock stanno sempre sul primo schermo, e sono opachi.
