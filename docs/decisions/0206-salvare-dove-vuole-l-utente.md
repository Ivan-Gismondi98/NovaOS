# 0206 — Salvare un file dove vuole l'utente

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare. La finestra di sistema è approvata, decisione [0205](0205-finestra-per-scegliere-un-file.md), che questa completa
- **Riferimenti:** Decisione [0176](0176-rustyshot.md)

## Contesto

Con la decisione 0205 un'applicazione riceve un file senza vedere i documenti. Mancava il contrario: RustyShot salvava solo in Immagini, l'unica cartella che riceve.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Chi scrive il file | La finestra di sistema, che ne riceve il contenuto | L'applicazione non ottiene alcuna cartella |
| Che cosa sa l'applicazione | Il nome che il file ha preso | Le basta per dire che è salvato |
| Nome | Lo propone l'applicazione, lo cambia l'utente | Uno che uscirebbe dalla cartella, o nascosto, viene ignorato |
| Estensione | Resta quella proposta | Senza, il file non si riconoscerebbe più |
| Un file con lo stesso nome | Non si sostituisce mai: si chiede un altro nome | È la regola di RustyFiles |
| Salvataggio | Con un nome provvisorio, che diventa quello definitivo alla fine | Un file incompleto non compare tra i documenti |
| Documenti | Scrivibili solo per la finestra aperta per salvare | Chi sceglie un file da leggere non può cambiarne |

RustyShot ha ora **Salva in…** accanto a **Salva**, che continua a usare Immagini senza domande.

## Conseguenze

- Su un disco esterno le modifiche diventano permanenti subito dopo il salvataggio, come con RustyFiles.
- Il file passa dalla memoria: al massimo 64 MiB.
- La finestra non crea cartelle nuove. Per ora si creano in RustyFiles.

## Verifica

Su Linux: cartella scelta, nome già usato, nomi non validi, estensione, chiavetta scrivibile solo durante il salvataggio, disco in sola lettura, finestra piccola. In QEMU, scenario `schermata`: `mario` salva un'immagine in una propria cartella con un altro nome, e il file riletto dal disco coincide con lo schermo.
