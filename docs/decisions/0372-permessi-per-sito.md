# 0372 — Permessi per sito

- **Stato:** Da rivedere
- **Data:** 31 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** specifica, cap. 21.2; decisioni [0300](0300-schede-e-impostazioni-del-browser.md), [0304](0304-scaricare-i-file.md), [0309](0309-conservare-i-cookie.md), [0324](0324-audio-e-video.md) e [0371](0371-un-motore-per-ogni-sito.md)

## Contesto

La specifica chiede permessi per sito. C'era solo quello delle notifiche: per il resto un sito poteva aprire schede, proporre file, farsi sentire e ricordare l'accesso, oppure nessuno poteva.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa si vieta | Suono, altre schede, file da scaricare, accesso ricordato dopo la chiusura | È ciò che i siti possono già fare con NOVA Browser |
| All'inizio | Tutto permesso, tranne le notifiche, che il sito deve chiedere | Una pagina ha già dei limiti: apre schede solo dopo un clic, suona solo dopo un clic, e ogni file si conferma |
| Dove si sceglie | Un pulsante accanto all'indirizzo, per il sito che si vede. Le impostazioni elencano i siti con dei limiti | Il rimedio deve stare vicino al fastidio |
| Per chi vale | Per il nome registrato: `video.esempio.it` ha gli stessi limiti di `esempio.it` | È la stessa regola dei motori separati |
| Chi decide | Il browser, anche se il motore non collabora | Il motore può essere ingannato da una pagina |
| Suono vietato | Escono periodi di silenzio al posto dei campioni | I video proseguono, e il tempo resta giusto |
| Che cosa si dice | Il pulsante conta le schede e i file non ammessi in quella pagina | Altrimenti un collegamento sembrerebbe rotto |

Fotocamera, microfono e posizione non hanno una scelta: il motore non li offre a nessun sito.

## Alternative scartate

- **Una domanda ogni volta:** stanca, e chi è stanco accetta.
- **Vietare JavaScript a un sito:** il motore non lo sa fare per una pagina sola. Resta possibile in futuro.

## Conseguenze

- Il divieto sulle altre schede vale anche per i collegamenti che ne aprono una: il motore non dice quale dei due casi è.
- Il suono si può vietare solo con un motore per ogni sito: altrimenti non si sa di quale pagina è.
- Una pagina che resta nel motore di un altro sito, come una finestra per entrare, segue per il suono i limiti di quel sito.
- I limiti si scrivono in chiaro nella cartella del browser, come i preferiti: chi legge quella cartella vede i nomi di quei siti.

## Verifica

Prove della finestra con motori simulati; motori veri su Linux; in QEMU, scenario `browser-siti`.
