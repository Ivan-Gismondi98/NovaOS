# 0260 — Ricerca sopra a ogni finestra

- **Stato:** Approvata; i dettagli sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor ha chiesto lo Spotlight di macOS e ha approvato il piano, con Sistema+Spazio per la ricerca. Le scelte segnate con * sono di chi lo ha realizzato
- **Riferimenti:** [launcher](0103-launcher-e-uscita.md), [impostazioni nel launcher](0248-impostazioni-nel-launcher.md), [scorciatoie](../design/NOVA_INTERACTION_SETTINGS.md#scorciatoie)

## Contesto

Il launcher cercava già applicazioni e impostazioni, ma è un pannello grande, legato alla barra o al dock. Per aprire una cosa di cui si conosce il nome serve qualcosa di più rapido, che si usi senza staccare le mani dalla tastiera e senza lasciare la finestra in uso.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove | Un pannello al centro, in alto, sopra a qualsiasi finestra. Resta in alto anche con la barra in basso* | Si trova sempre nello stesso posto, e cresce verso il basso con i risultati |
| Come si apre | Sistema+Spazio, Sistema+F o la lente nella barra. La principale è poi diventata [Sistema+F](0262-ricerca-da-una-finestra-di-windows.md). Il launcher passa a Maiusc+Sistema+Spazio | Sono i tasti di macOS. Il launcher resta anche nella barra e nel dock |
| Che cosa trova | Applicazioni, impostazioni e comandi: blocca lo schermo, cattura lo schermo, Non disturbare, esci, riavvia, spegni | I documenti sono arrivati con la [seconda tappa](0261-documenti-nella-ricerca.md) |
| Risultato di Invio | Il primo della lista, già scelto. È quello con il nome uguale al testo, poi quello che inizia così, poi il primo dell'ordine abituale. Il suo gruppo sale in cima* | Ciò che Invio apre si deve sempre vedere |
| Tastiera | Resta nel campo. Le frecce scelgono un altro risultato mentre si continua a scrivere | Non serve passare dal campo all'elenco |
| Uscita, riavvio e spegnimento | Chiedono sempre conferma, con Annulla già scelto. Se il nome non è scritto per intero non passano davanti agli altri risultati* | Premere Invio due volte non spegne il computer |
| Quanti risultati | Al massimo sei applicazioni e cinque impostazioni* | Le altre si trovano scrivendo di più |
| Lettore dello schermo | Il campo dice che cosa apre Invio, il gruppo e la posizione, e lo ripete quando cambia | Chi non vede sceglie senza lasciare il campo |
| Riservatezza | Nessuna rete, nessun indice, nessuna cronologia di ciò che si cerca. Con lo schermo bloccato non si apre | Le parole cercate dicono molto di una persona |

## Scorciatoie già cambiate

Chi aveva assegnato ad altro una delle combinazioni ora usate da ricerca e launcher conserva la propria scelta. L'operazione ne prende un'altra delle proprie, se è libera, altrimenti resta senza: si può riassegnare nelle Impostazioni. Lo stesso vale per i profili salvati con una versione precedente.

Chi non aveva cambiato nulla trova la ricerca su Sistema+Spazio, dove prima c'era il launcher.

## Alternative

- **Ingrandire il launcher.** Un solo pannello, ma chi cerca non ha bisogno di preferite e recenti, e il launcher sta vicino alla barra.
- **Lasciare Sistema+Spazio al launcher.** Nessuna abitudine da cambiare. Il Señor ha scelto la ricerca.
- **Un'applicazione separata.** Non potrebbe stare sopra alle finestre né conoscere applicazioni e comandi senza nuovi permessi.

## Conseguenze

- `nova-ui` permette a un campo di testo di usare le frecce su e giù per scegliere un risultato, con `Application::choose`.
- `nova-ui-core` ha `Node::hint`, ciò che il lettore dello schermo aggiunge a un campo.
- La barra ha un pulsante in più: con Tab gli elementi seguenti si spostano di un posto.
- Ciò che si preme prima che il pannello compaia va alla finestra in uso, come per il launcher.

## Verifica

Su Linux, prove di `nova-desktop` e `nova-preferences`. In QEMU lo scenario `ricerca`: tre utenti, tre temi, testo al 150%, tastiera, mouse e tocco, confrontando ogni punto dello schermo. Su un computer fisico non è ancora provata.
