# 0249 — RustyShot conserva una parte dello schermo

- **Stato:** Presa per delega, da rivedere con il responsabile del progetto
- **Data:** 28 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** decisioni [0176](0176-rustyshot.md) e [0212](0212-rustyphotos.md)

## Contesto

RustyShot salvava sempre lo schermo intero. Chi vuole mostrarne solo una parte conservava anche il resto, che può contenere dati riservati.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Quando si sceglie | Dopo la pressione di Stamp, sull'anteprima | Stamp continua a fermare i menu aperti, e non serve un'altra scorciatoia |
| Come | Si trascina sull'immagine, con il mouse o con un dito. Con la tastiera le frecce spostano il riquadro, e con Maiusc ne cambiano le dimensioni | Ogni modo di usare il computer arriva allo stesso risultato |
| Precisione | Quella dell'anteprima. Le misure in pixel sono scritte sotto | Basta per ciò che si vede. Un ritaglio della parte già scelta è più preciso |
| Che cosa si salva | Solo i pixel del riquadro | Il resto non finisce nel file, nemmeno nascosto |
| Ripensamenti | «Intera» torna all'immagine di partenza, finché la finestra è aperta | Un riquadro sbagliato non costringe a rifare tutto |
| Un dito | Un'applicazione può scegliere che trascini un componente invece di scorrere | Serve anche a RustyPhotos, dove un dito ora sposta l'immagine ingrandita |
| Due dita | Un'applicazione può riceverne distanza e spostamento. RustyPhotos le usa per ingrandire | È il gesto che tutti provano su un'immagine. I gesti con tre dita restano del sistema |

## Alternative

- **Schermo oscurato con selezione immediata**, prima di aprire la finestra. È più rapido, ma richiede una finestra a tutto schermo sopra alle altre: un permesso che oggi nessuna applicazione ha.
- **Scelta di una finestra.** Il servizio grafico dovrebbe dire a RustyShot dove stanno le finestre delle altre applicazioni. Va deciso a parte.

## Conseguenze

- RustyShot non riceve permessi nuovi.
- L'immagine intera resta in memoria, compressa, finché la finestra è aperta.

## Verifica

Vedi [RustyShot](../apps/rustyshot.md#prove).
