# RustyFiles

Il programma con cui si aprono, copiano, spostano ed eliminano i file. Le scelte e i motivi sono nella [decisione 0106](../decisions/0106-rustyfiles.md). Il nome è provvisorio: ne esiste già uno uguale (questione R-03 della specifica).

![RustyFiles in NOVA OS: una lettera con la sua anteprima in NOVA Pure, e una cartella nuova in NOVA Deep Blue con il testo grande](../design/prototipo/nova-os-rustyfiles.jpg)

*Schermate reali in QEMU, affiancate.*

## Uso

| Parte | Che cosa fa |
|---|---|
| Colonna a sinistra | Documenti, dischi esterni collegati e Cestino |
| Schede | Fino a sei cartelle aperte insieme |
| Elenco | Il primo clic sceglie, il secondo apre. «Scegli più elementi» serve anche con il tocco |
| Cerca qui | Trova per nome nella cartella e in quelle che contiene, senza badare a maiuscole e accenti |
| Dettagli | Dimensione, data e inizio dei file di testo |

| Tasti | Azione |
|---|---|
| Ctrl+C, Ctrl+X, Ctrl+V | Copia, taglia, incolla |
| Ctrl+Z | Annulla |
| Ctrl+A | Sceglie tutto |
| Ctrl+T, Ctrl+W | Apre e chiude una scheda |
| F2, F5, Canc | Rinomina, aggiorna, elimina |
| Alt+Sinistra, Alt+Destra, Alt+Su | Indietro, avanti, cartella superiore |

## Che cosa protegge i file

- **Un originale non viene mai modificato.** Uno spostamento lo elimina solo quando la copia è completa, riletta, confrontata e permanente.
- **Una copia compare solo quando è completa.** Fino ad allora ha un nome provvisorio e nascosto. Se il computer si spegne, RustyFiles la elimina quando riapre quella cartella.
- **Nulla viene sostituito.** Se il nome è occupato, il nuovo elemento diventa «lettera (2).txt».
- **Un originale cambiato durante lo spostamento resta dov'è,** e RustyFiles lo dice.
- **Elimina sposta nel Cestino.** Solo l'eliminazione definitiva chiede conferma, e Invio da solo sceglie di non eliminare.
- **Si annullano** copie, spostamenti, nuovi nomi, cartelle create ed eliminazioni, fino alle ultime 50 azioni e finché la finestra resta aperta. Ciò che si annulla dopo una copia finisce nel Cestino.

Il Cestino è la cartella nascosta `.cestino` nei documenti. Ogni elemento conserva il proprio posto di prima.

## Diritti

È un'[applicazione del sistema](gestore-delle-applicazioni.md#applicazioni-del-sistema), isolata come le altre. Riceve soltanto:

- i documenti dell'utente, in lettura e scrittura;
- l'accesso ai [dischi esterni](../storage/dischi-esterni.md), che apre in sola lettura e solo quando l'utente li sceglie.

Non vede i dati delle altre applicazioni, i file di un altro utente né quelli del sistema. Chiude un disco esterno quando nessuna scheda lo mostra: finché è aperto, le copie di sicurezza non potrebbero scriverci.

## Prove

Su Linux:

- copie e spostamenti tra dischi interrotti a ogni passo: l'originale o la sua copia completa ci sono sempre, e nessuna copia incompleta ha un nome definitivo;
- nomi occupati, cartelle dentro a sé stesse, originali cambiati nel frattempo, collegamenti, Cestino interrotto o alterato;
- la finestra usata con mouse e tastiera su cartelle vere: schede, ricerca, annullamento, conferme, disco tolto, chiusura durante una copia, testo al 200% nella finestra più piccola.

In QEMU, scenario `rustyfiles`, con la vera sessione e una chiavetta USB, confrontando ogni punto dello schermo con l'immagine attesa, tranne le date di oggi:

- `mario`, con il mouse: anteprima, due schede, copia dalla chiavetta, ricerca, eliminazione definitiva;
- `anna`, con testo grande: apre con uno schermo tattile virtuale, elimina e annulla con i tasti, crea e rinomina una cartella;
- dopo lo spegnimento, `nova-dev` controlla i file sul disco e che la chiavetta sia identica a prima.

**Non provato in QEMU:** uno spegnimento durante una copia, provato solo su Linux; uno spostamento tra due dischi, perché quelli esterni sono in sola lettura.

**Richiede uno schermo tattile fisico:** comodità e precisione del tocco sull'elenco.

## Limiti attuali

- Nessuna applicazione apre ancora i file: RustyFiles ne mostra i dettagli e, se sono di testo, l'inizio.
- Mancano le anteprime delle immagini, gli archivi compressi e il trascinamento.
- Sui dischi esterni non si può scrivere, e il loro nome non è ancora noto: compare la dimensione.
- L'elenco mostra 1000 elementi, e la ricerca ne trova al massimo 500.
- La data è quella UTC: il sistema non conosce ancora il fuso orario.
- I file con un nome che inizia con un punto non si vedono.
