# RustyShot

Conserva un'immagine di ciò che mostra lo schermo. Le scelte e i motivi sono nelle decisioni [0176](../decisions/0176-rustyshot.md) e [0249](../decisions/0249-una-parte-dello-schermo.md). Il nome è provvisorio.

![RustyShot in NOVA OS: l'anteprima dello schermo con un menu aperto in NOVA Pure, e un'immagine ancora da salvare in NOVA Deep Blue](../design/prototipo/nova-os-schermata.jpg)

*Schermate reali in QEMU, affiancate.*

## Uso

1. Premi **Stamp**. Un menu aperto resta aperto e fa parte dell'immagine; la finestra di RustyShot no.
2. Guarda l'anteprima. Se ci sono più schermi, scegli quale.
3. Se te ne serve solo una parte, premi **Ritaglia** e trascina sull'immagine, con il mouse o con un dito. Con la tastiera le frecce spostano il riquadro e con Maiusc ne cambiano le dimensioni. **Usa il riquadro** conferma, **Intera** torna indietro.
4. **Salva** la mette in Documenti, nella cartella Immagini. **Salva in…** chiede dove e con che nome, nella finestra di sistema. **Scarta** non lascia nulla.

- Se [RustyFiles](rustyfiles.md) è già aperto su quella cartella, l'immagine vi compare da sola.
- I nomi sono `Schermo 1.png`, `Schermo 2.png` e così via: un'immagine esistente non viene mai sostituita.
- Se il computer si spegne durante il salvataggio, non resta un'immagine incompleta tra i documenti.
- La scorciatoia si cambia in Impostazioni, [Tastiera](../design/NOVA_INTERACTION_SETTINGS.md#scorciatoie).
- Il suono è `interfaccia.schermata`, che ognuno può spegnere.

## Permessi

RustyShot riceve la sola cartella Immagini e il diritto di leggere lo schermo. Lo può avviare soltanto la scrivania, cioè l'utente: un'altra applicazione no. Con **Salva in…** è la [finestra di sistema](../decisions/0206-salvare-dove-vuole-l-utente.md) a scrivere il file: RustyShot ne conosce solo il nome. Come per ogni programma, in alto compare l'avviso che sta leggendo lo schermo, e a schermo bloccato la lettura è rifiutata.

Per le altre applicazioni vale sempre il [permesso `schermo`](../services/permessi.md), chiesto a ogni sessione.

## Prove

- **Su Linux:** ogni pixel del file, nomi già in uso, cartella assente, più schermi, una parte scelta con mouse, dito e tastiera, salvataggio altrove, rinuncia, finestra piccola.
- **In QEMU, scenario `schermata`:** un utente salva lo schermo con un menu aperto e poi un'altra immagine in una cartella scelta da lui; un altro apre sei immagini insieme, le scarta e di una aperta dal dock salva solo un riquadro. Dopo lo spegnimento le immagini si rileggono dal disco e si confrontano con ciò che lo schermo mostrava, tranne barra e dock.

## Limiti attuali

- Non si può scegliere una finestra: serve un riquadro. Il riquadro segue i punti dell'anteprima, più grandi di quelli dello schermo.
- Non si può scrivere o disegnare sull'immagine, né copiarla negli appunti, che accettano solo testo.
- Non registra video.
