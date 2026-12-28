# RustyPhotos

Mostra le immagini JPEG e PNG dei documenti. Le scelte e i motivi sono nella [decisione 0212](../decisions/0212-rustyphotos.md). Il nome è provvisorio.

![RustyPhotos in NOVA OS: una fotografia aperta da RustyFiles in NOVA Pure, e un'immagine con testo grande in NOVA Deep Blue](../design/prototipo/nova-os-immagini.jpg)

*Schermate reali in QEMU, affiancate.*

## Uso

In [RustyFiles](rustyfiles.md) scegli un'immagine e premi **Apri**, oppure fai un secondo clic. Aperta dal menu delle applicazioni, mostra l'ultima salvata in Documenti, nella cartella Immagini.

| Azione | Mouse | Tastiera |
|---|---|---|
| Immagine precedente o successiva | Frecce in basso | Sinistra e Destra, Pag Su e Pag Giù |
| Ingrandire e ridurre | Rotellina, «Ingrandisci», «Riduci» | + e - |
| Spostarsi in un'immagine ingrandita | Trascinare | Frecce |
| Vederla intera | «Adatta» | 0 |
| Ruotare di un quarto di giro | «Ruota» | R |

Su uno schermo tattile un dito sposta l'immagine ingrandita e due dita la ingrandiscono, la riducono e la spostano. Il punto tra le dita resta tra le dita.

Le immagini aggiunte alla cartella compaiono dopo qualche secondo. Quella che stai guardando resta anche se viene eliminata.

In basso si leggono nome, posizione nella cartella, dimensioni e ingrandimento. La rotazione non cambia il file.

## Permessi

Vede soltanto la cartella dell'immagine aperta, in sola lettura, e quelle che contiene. Non ha rete, microfono, schermo o altri documenti. Solo l'utente e RustyFiles la possono aprire.

## Prove

- **Su Linux:** la finestra con mouse, dito e tastiera su immagini vere: ordine, file rovinato o assente, cartella vuota, ingrandimento, spostamento fino al bordo, rotazione, cartella che cambia, testo al 200% nella finestra più piccola. Lettura di immagini girate, progressive, trasparenti, troncate e alterate.
- **In QEMU, scenario `rustyphotos`:** `mario` apre una fotografia da RustyFiles, la ingrandisce, la trascina, passa alla successiva e la ruota. `anna`, con testo grande, la apre dal dock e la ingrandisce con i pulsanti e con due dita. Ogni punto dello schermo si confronta con l'immagine attesa.

## Limiti attuali

- Solo i documenti: un'immagine su un disco esterno va prima copiata.
- Solo JPEG e PNG, con i [limiti dell'anteprima](rustyfiles.md#limiti-attuali).
- Oltre 6 milioni di pixel l'immagine si vede ridotta, anche ingrandita.
- I profili di colore vengono ignorati, e le immagini animate restano ferme.
