# NOVA Browser

La finestra con cui si guardano le pagine. È la seconda tappa della [decisione 0229](../decisions/0229-servo-in-nova-os.md): **apre solo le pagine di prova che contiene, non ancora i siti**. Le scelte sono nella [decisione 0237](../decisions/0237-finestra-di-nova-browser.md), il programma che disegna le pagine in [Motore](motore.md).

![NOVA Browser in NOVA OS: la un modulo con il menu aperto, e la stessa pagina con un altro tema e ingrandita](../design/prototipo/nova-os-browser.jpg)

*Schermate reali in QEMU, affiancate.*

## Uso

La pagina iniziale si apre subito, mentre il motore si prepara. Da lì si sceglie una pagina di prova: testo e colori, moduli, disegno con JavaScript.

| Azione | Con il mouse o le dita | Con la tastiera |
|---|---|---|
| Scrivere un indirizzo | Campo in alto | Ctrl+L, poi Invio |
| Indietro e avanti | Prime due frecce | Alt+Sinistra e Alt+Destra |
| Ricaricare o interrompere | Terzo pulsante | F5, Esc |
| Scorrere | Rotellina, o un dito sulla pagina | Frecce, Pag su e Pag giù |
| Copiare e incollare | | Ctrl+C, Ctrl+X e Ctrl+V |

- **Un sito vero** mostra l'avviso «I siti arrivano con la prossima tappa». Non parte alcuna richiesta.
- **Un testo che non è un indirizzo** mostra un avviso. Non viene cercato né inviato.
- **Se il motore si interrompe** o non risponde, al posto della pagina c'è «Riapri», che ne avvia un altro. Le altre applicazioni non se ne accorgono.
- **Se la memoria non basta** il browser non si apre e spiega perché: servono 700 MiB liberi per la sessione. Le prove usano un computer con 2 GB.

## Che cosa può fare il programma

Il browser non chiede permessi: non ha rete né documenti. Il motore ha ancora meno, solo i file del proprio pacchetto e una cartella temporanea.

- La pagina riceve un riquadro sotto la barra e non può disegnare altrove.
- Menu, avvisi e domande di una pagina li disegna il browser, che scrive sopra chi li chiede. Dal secondo in poi si possono fermare.
- La pagina non legge gli appunti: riceve un testo solo quando lo incolli.
- Cronologia e dati delle pagine restano in memoria e spariscono con la finestra.

Un'applicazione può avviare un motore solo se il suo [manifesto](../apps/pacchetti.md#manifesto) contiene `motore = sì`, e solo quello del proprio pacchetto. Per le altre il programma che lo esegue non esiste. RustyStore e le Impostazioni lo indicano nella riga «Pagine web».

## Provarlo

```sh
cargo nova engine --test
cargo nova run --scenario browser --timeout 420
```

Il primo comando prepara `target/nova/motore/nova-browser.nova`: vedere [Preparare il pacchetto](motore.md#preparare-il-pacchetto).

| Prova | Dove |
|---|---|
| Pagina iniziale prima del motore; collegamenti, testo, menu, domande, invio di un modulo, indietro, avanti, ricarica; copia e incolla; metà schermo, rotellina, dito, schermo intero | Scenario `browser`, utente `mario` |
| Dito, tema scuro e ingrandimento al 150% | Scenario `browser`, utente `anna` |
| Un sito, delle parole e un collegamento esterno: nei pacchetti usciti dalla scheda di rete non c'è alcun loro nome | Scenario `browser` |
| Motore interrotto, che risponde a caso, che usa troppa memoria o manda un'immagine troppo grande, due volte ciascuno; motore che non risponde | Scenario `browser-guasti` |
| Un'altra applicazione non può avviare un motore | Scenario `browser-guasti` |
| Memoria insufficiente, con un'altra applicazione aperta | Scenario `browser-memoria` |
| Comportamento della finestra con un motore simulato | `browser/nova-browser/tests` |

In ogni scenario la finestra si usa con mouse, tastiera e tocco virtuali, e ogni immagine si confronta con quella che lo stesso programma produce su Linux.

## Misure

28 dicembre 2026, finestra da 1000 × 680 punti, quattro processori emulati da QEMU: un computer vero è molto più veloce, ma non è ancora stato provato.

| Misura | NOVA OS in QEMU |
|---|---|
| Motore pronto, dopo l'apertura della finestra | 10-13 s |
| Prima pagina, a motore pronto | 21-25 s |
| Installazione del pacchetto, provata una volta | 106 s |
| Pagina successiva, compresi i controlli della prova | circa 5 s |

Il tempo della prima pagina scritto nel registro a volte è troppo breve, perché conta un'immagine ancora vuota: questi valori vengono dalle prove in cui era corretto.

Il disegno senza scheda video occupa quasi tutto questo tempo, che cresce con la grandezza della finestra: vedere le [misure del motore](motore.md#misure).

## Limiti

- Una sola finestra, senza schede, preferiti, cronologia conservata, scaricamenti, stampa, audio e video.
- Il lettore dello schermo legge la barra, gli avvisi e le domande, non il contenuto della pagina.
- Cinese, giapponese e coreano si possono vedere, se il carattere c'è, ma non comporre.
- Un collegamento che chiede un'altra finestra non fa nulla.
- Una pagina che impiega più di 60 secondi si considera bloccata.
- Con lo schermo ingrandito al 150% Servo non disegna la sottolineatura dei collegamenti.
- Valgono anche i [limiti del motore](motore.md#limiti).
