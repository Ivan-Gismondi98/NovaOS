# Copie di sicurezza

`storage/nova-backup` copia cartelle in un archivio cifrato, su un disco scelto dall'utente, e le ripristina. Le scelte e i motivi sono nella [decisione 0077](../decisions/0077-copie-di-sicurezza.md).

**Oggi è una libreria provata, non ancora un'applicazione:** mancano l'interfaccia, i dischi esterni nelle sessioni e l'avvio automatico.

## Archivio

| Nome | Contenuto |
|---|---|
| `copie.nova` | Versione, identificativo e chiave dei dati, cifrata con quella di recupero |
| `blocchi/` | Parti dei file, al massimo di 1 MiB, cifrate. Quelle uguali si conservano una volta sola |
| `copie/` | Un file per ogni copia, con totali e parti dell'elenco dei file |

L'elenco dei file è diviso in parti e cifrato come i file: nomi, date e struttura delle cartelle non si vedono.

## Chiavi

| Chiave | Dove sta | A che cosa serve |
|---|---|---|
| Dei dati | Cifrata nell'archivio e tra i segreti dell'utente | Cifra tutto il resto |
| Di recupero | Solo su carta, 9 gruppi di 4 caratteri | Apre l'archivio da qualsiasi computer |

La chiave di recupero si mostra una volta sola e si può sostituire. Nel testo non contano maiuscole, spazi e trattini, e un carattere sbagliato viene riconosciuto.

Chi ha conservato il vecchio file `copie.nova` insieme alla chiave di recupero precedente può ancora aprire l'archivio: dopo un furto conviene crearne uno nuovo.

## Operazioni

| Operazione | Regola |
|---|---|
| Copia | Scrive prima le parti e per ultimo il file della copia: se si interrompe, la copia non compare |
| Ripristino | Tutto, una cartella o un file. I file esistenti restano, se l'utente non conferma la sostituzione |
| Controllo | Legge tutto. Le parti alterate si riscrivono con la copia successiva, se i file le contengono ancora |
| Scadenza | Una copia scade dopo 90 giorni. L'ultima completa resta sempre |
| Eliminazione | Toglie le copie indicate, poi le parti che nessuna usa più |

- Un file si ripristina con un altro nome e prende il proprio solo quando è completo e controllato.
- Un file con una parte alterata non si ripristina, nemmeno in parte, e compare nell'esito.
- Con una copia illeggibile non si elimina nessuna parte, perché non si sa quali usi.

## Prove

Su Linux: ripristino di ogni copia, chiavi errate, ogni parte alterata, copie interrotte a ogni scrittura, nomi e contenuti non leggibili nell'archivio, percorsi che uscirebbero dalla cartella, elenchi lunghi, copie scadute.

In QEMU, scenario `std`: `userland/nova-backup-test` crea due copie, controlla, ripristina ed elimina in NOVA OS. Poi `cargo nova` apre lo stesso archivio su Linux con la sola chiave di recupero.

## Limiti attuali

- I contenuti non sono compressi, e date dei file e collegamenti non si copiano.
- L'elenco di una copia sta tutto in memoria durante il ripristino.
- Un solo programma per volta può modificare un archivio.
- Un file modificato durante la copia può risultare in parte vecchio e in parte nuovo.
- Il disco esterno non può essere scelto da una sessione: arriverà con la tappa successiva.
