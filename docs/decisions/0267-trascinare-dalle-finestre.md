# 0267 — Trascinare dalle finestre al dock

- **Stato:** Approvata, terza tappa del dock; i dettagli sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor, il 28 dicembre 2026
- **Riferimenti:** [dock in tre parti](0265-dock-in-tre-parti.md), [applicazioni trascinate](0266-applicazioni-trascinate-nel-dock.md), [RustyFiles](../apps/rustyfiles.md), [RustyStore](../apps/rustystore.md)

## Contesto

Nel dock si trascinava solo da ciò che disegna la scrivania. Una finestra non sa che cosa c'è fuori dai propri bordi, e un'altra non deve sapere che cosa le passa sopra.

## Decisione

| Da dove | Che cosa | Dove si lascia | Effetto |
|---|---|---|---|
| RustyStore | Un'applicazione installata | Sulle applicazioni del dock | Resta fissata lì |
| RustyFiles | Una cartella dei documenti | Accanto al Cestino | Resta nel dock, e un clic la apre in RustyFiles |
| RustyFiles | Uno o più documenti, anche cartelle | Sul Cestino del dock | Vanno nel Cestino, e si può annullare |
| Dock | Una cartella fissata | Lungo il dock o fuori | Cambia posto, o si toglie dal dock; i documenti non cambiano |

Una cartella si toglie anche con Canc, dopo averla raggiunta con la tastiera. Le cartelle nel dock sono al massimo quattro. Lasciare altrove, o premere Esc, non cambia nulla.

Con le dita vale la regola degli elenchi: un dito che resta fermo 0,4 secondi e poi si muove trascina, altrimenti l'elenco scorre. Ora vale anche in RustyFiles e RustyStore.

## Chi sa che cosa

```text
finestra ── Carry(genere, nome) ──> servizio grafico ── CargoOut(genere) ──> scrivania
                                          │  <── TakeCargo(dock o Cestino), solo dopo il rilascio
                                          ├── dock:    News::Cargo(genere, nome) ──> scrivania
                                          └── Cestino: CargoDiscarded ──> finestra, che elimina
```

- **Durante il passaggio** la scrivania conosce solo il genere: applicazione, cartella o documenti. Per questo l'icona che segue la mano è generica.
- **Al rilascio** il servizio consegna il nome solo se la scrivania lo accetta nel dock.
- **Sul Cestino** la scrivania non riceve nemmeno il nome. Elimina RustyFiles, che ha già accesso ai documenti: la scrivania non ottiene alcun permesso in più.
- Le altre finestre non sanno nulla, nemmeno che si sta trascinando.
- Una finestra può offrire qualcosa solo mentre ha il puntatore o un dito premuto, e mai con lo schermo bloccato. Un programma non può quindi mettere nulla nel dock da sé.
- Solo la scrivania può chiedere ciò che si è lasciato. Qualunque altro programma ci provi perde il collegamento.

La scrivania non si fida di ciò che riceve: un'applicazione deve essere installata, e il percorso di una cartella deve restare nei documenti.

## Dove si conservano le cartelle

In `preferenze/<numero dell'utente>-cartelle.txt`, come le altre [preferenze](../services/preferenze.md#cartelle-del-dock). Le legge soltanto la sessione, perché i nomi dicono qualcosa di chi usa il computer. Se una cartella è stata spostata o eliminata, RustyFiles lo dice quando la si apre, e mostra quella che la conteneva.

## Una correzione alla seconda tappa

Sollevando un'icona dal dock, il posto si calcolava su un dock non ancora ristretto. A volte le altre facevano spazio nel punto sbagliato. Ora il posto lasciato libero resta aperto finché l'icona non si sposta.

## Alternative

- **La scrivania legge i documenti ed elimina da sé.** Avrebbe accesso a tutti i file dell'utente per una sola azione.
- **Mostrare subito nome e icona veri.** La scrivania li conoscerebbe anche se l'utente poi rinuncia.
- **Trascinare tra due applicazioni qualsiasi.** Ogni finestra dovrebbe sapere che cosa le passa sopra. Per ora si usano copia e incolla.
- **Pannello con il contenuto della cartella, accanto al dock.** Servirebbe alla scrivania l'elenco dei file. Un clic apre RustyFiles.

## Conseguenze

- Il protocollo del servizio grafico ha due richieste, tre eventi e una notizia in più. Nessuna modifica al kernel e nessuna libreria nuova.
- Una cartella si aggiunge al dock solo trascinandola: con la tastiera si può aprire e togliere, non aggiungere.
- Un gesto così rapido da finire prima che la finestra lo riconosca non fa nulla.
- Dai dischi esterni non si fissano cartelle.
- Se la scrivania si interrompe durante un trascinamento, le finestre continuano e ciò che si trascinava resta dov'era.

## Costo

Misura su Linux, nel contenitore di sviluppo, con uno schermo 3840×2160 al 200%: una cartella trascinata in 200 passi da RustyFiles al Cestino, mentre giravano altre prove.

| Parte | Mediana | Massimo |
|---|---|---|
| Immagine del servizio grafico, fuori dalla finestra | 2,4 ms | 3,5 ms |
| Immagine del servizio grafico, dentro alla finestra | 6,8 ms | 9,7 ms |
| Sapere se è fuori, a ogni movimento | meno di 0,01 ms | 0,07 ms |

Dentro alla finestra pesa anche la scritta che segue la mano, disegnata da RustyFiles come prima di questa tappa: 3,3 ms, al massimo 9,8. Il limite a 60 immagini al secondo è 16,7 ms.

## Verifica

Su Linux, prove di `nova-display-protocol`, `nova-window-manager`, `nova-desktop`, `nova-ui`, `nova-preferences`, `rusty-files` e `rusty-store`. In QEMU lo scenario `rustystore` trascina con il mouse un'applicazione, prima e dopo averla installata. Lo scenario `dock` trascina cartelle e documenti con il mouse, e con un dito con il dock di lato e il testo al 150%; dopo lo spegnimento Linux controlla sul disco le cartelle fissate e i documenti eliminati. Ogni punto dello schermo si confronta con l'immagine attesa. Questa tappa non è ancora provata sul computer di Il Señor.
