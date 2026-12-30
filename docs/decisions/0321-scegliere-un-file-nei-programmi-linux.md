# 0321 — Scegliere un file nei programmi per Linux

- **Stato:** Da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** ancora nessuno. Il piano per le applicazioni di ArtCraft è approvato; questa scelta è dell'autore
- **Riferimenti:** decisioni [0205](0205-finestra-per-scegliere-un-file.md), [0206](0206-salvare-dove-vuole-l-utente.md) e [0310](0310-programmi-linux-con-vulkan.md)

## Contesto

Le applicazioni di ArtCraft non disegnano la finestra per aprire e salvare i file: la chiedono a un servizio del desktop o, se manca, al programma `zenity`. In NOVA OS non c'erano né l'uno né l'altro. GridCraft e DeckCraft non potevano salvare, e in WordCraft non si apriva «salva con nome».

La finestra di sistema della decisione 0205 consegna una copia del file. A queste applicazioni non basta: devono riaprire e salvare lo stesso file.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Come la chiede il programma | Eseguendo `/usr/bin/zenity`, a cui risponde il traduttore. Se il pacchetto contiene il suo, vale quello | I programmi non si modificano, e non serve portare in NOVA OS il servizio di Linux |
| Quale finestra | Quella di sistema, uguale per ogni applicazione | L'utente ne impara una sola, e il nome di chi chiede lo scrive il gestore |
| Che cosa riceve il programma | Il percorso del file dentro i Documenti | Li può già leggere: il percorso non gli dice nulla di nuovo |
| Chi la può usare | Solo chi ha il permesso di leggere i documenti. Lo comunica il gestore delle applicazioni alla finestra | Dal percorso si conoscono i nomi delle cartelle |
| Dischi esterni | Non si vedono | Il permesso non li comprende |
| Salvataggio | L'utente sceglie cartella e nome; il file lo scrive il programma. Un nome già usato si rifiuta | È la regola delle altre applicazioni |

## Alternative

- **Un pacchetto con `zenity` vero.** Porterebbe in ogni applicazione le librerie GTK e una finestra diversa da quella di NOVA OS.
- **Il servizio di Linux, `xdg-desktop-portal`.** Richiede D-Bus, un sistema di messaggi che nessun altro programma provato usa. Si potrà aggiungere quando servirà.
- **Consegnare una copia.** «Salva» modificherebbe la copia, e l'utente non ritroverebbe le modifiche nel proprio file.

## File in memoria che crescono

Il componente che disegna, Mesa, ingrandisce un file in memoria di 4 KB alla volta. Il traduttore lo copiava per intero a ogni passo: PDFCraft occupava oltre 2 GB per aprirsi, contro i 90 MB circa che usa su Linux. Ora un file che cresce riceve 1 GB di indirizzi, senza occupare memoria, e si allunga sul posto.

## Conseguenze

- Le applicazioni con finestre che usano `zenity` aprono e salvano senza modifiche al loro pacchetto.
- Le estensioni dei file possono avere fino a 16 lettere: `.deckcraft` ne ha nove.
- GridCraft, DeckCraft e PDFCraft funzionano con 1,5 GB di memoria, come WordCraft.

## Limiti

- Una cartella si sceglie dalla [decisione 0326](0326-file-osservati-sveglie-e-prese.md) in poi. Si apre un file alla volta anche se il programma ne accetta di più.
- I messaggi e le domande che un programma affida a `zenity` non si mostrano.
- Per sostituire un file esistente si usa «salva» dopo averlo aperto, non «salva con nome».

## Verifica

Su Linux: argomenti di `zenity`, percorsi consegnati, nomi già usati, dischi esterni nascosti. In QEMU: gli scenari `wordcraft`, `gridcraft` e `deckcraft` salvano dalla finestra di sistema, e il file si rilegge su Linux con il programma da riga di comando della stessa versione; `pdfcraft` apre un PDF. Lo scenario `linux` ingrandisce un file in memoria a piccoli passi.
