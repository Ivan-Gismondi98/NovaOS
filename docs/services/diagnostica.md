# Diagnostica locale

A ogni avvio il sistema scrive un resoconto sullo stato del computer: serve a capire perché qualcosa non funziona, e a sapere quali dispositivi mancano di un driver. Le scelte e i motivi sono nella [decisione 0085](../decisions/0085-diagnostica-locale.md).

È un file di testo, `diagnostica/sistema.txt` nel volume dei dati, che sostituisce quello dell'avvio precedente:

```text
NOVA OS, diagnostica locale

Versione: 1.0.0
Avvio: 2026-12-26T20:45:00Z
Processore: QEMU TCG CPU version 2.5+
Memoria per i programmi: 143 MiB

Dispositivi
- 1af4:1042, disco: disco
- 8086:2922, disco: sata
- 8086:2930, bus: NESSUN DRIVER

Servizi
- registro: avviato
- rete: escluso, manca un dispositivo utilizzabile
```

Nella stessa cartella, `aggiornamento-fallito.txt` ricorda con un numero l'ultimo [aggiornamento fallito](../boot/versioni-del-sistema.md) già segnalato con un suono, che così non si ripete a ogni avvio.

## Riservatezza

- Il resoconto **non contiene** nomi di utenti o di file, indirizzi, numeri di serie e identificatori dei dischi.
- Nessuno lo invia. Una persona può leggerlo per intero prima di decidere se mostrarlo a qualcuno.
- Le applicazioni e le sessioni non vedono la cartella.

Accessi, permessi e interruzioni dei servizi stanno invece nel [registro delle operazioni](registro-delle-operazioni.md).

## Prove

Su Linux: forma del testo, nomi su più righe o troppo lunghi. In QEMU, `sistema`: Linux legge il resoconto dal disco e controlla dispositivi, servizi avviati e servizi esclusi.

## Limiti attuali

- Manca il programma con cui un amministratore lo legge.
- Se il sistema si ferma prima di avviare i servizi, resta il resoconto precedente. L'ambiente di recupero non ne scrive uno.
- Dice quale driver è adatto a un dispositivo, non se poi si è interrotto.
