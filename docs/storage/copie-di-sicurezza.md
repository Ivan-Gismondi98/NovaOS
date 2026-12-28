# Copie di sicurezza

`storage/nova-backup` copia cartelle in un archivio cifrato, su un disco scelto dall'utente, e le ripristina. Le scelte e i motivi sono nelle decisioni [0077](../decisions/0077-copie-di-sicurezza.md), [0115](../decisions/0115-copie-automatiche.md) e [0209](../decisions/0209-pagina-delle-copie.md).

Si usano dalle [Impostazioni](../apps/impostazioni.md#copie-di-sicurezza): lì si sceglie il disco, si legge la chiave di recupero e si ripristinano i documenti.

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

## Copie automatiche

`storage/nova-backup-agent` lavora in secondo piano mentre la sessione è aperta. La sessione gli concede la cartella personale in sola lettura, i [dischi esterni](dischi-esterni.md) e i soli segreti delle copie.

1. Quando si collega un disco ext4, cerca la cartella `Copie NOVA OS` con l'archivio dell'utente. Senza, il disco resta com'è.
2. Se l'ultima copia ha più di 24 ore ne fa una nuova, poi elimina quelle scadute.
3. Chiude il disco, che da quel momento si può togliere.

- Se il disco viene tolto durante una copia, quelle precedenti restano. La successiva riusa le parti già scritte.
- Se qualcun altro sta leggendo il disco, o dopo un errore, riprova dopo 5 minuti.
- Un suono segnala la prima copia non riuscita, non i tentativi successivi. Un disco occupato non conta. Vedere [suoni di sistema](../audio/suoni-di-sistema.md#eventi-del-sistema).
- Finché l'utente non ha scelto un disco il programma non fa nulla.

## Comandi delle Impostazioni

Le Impostazioni parlano con il programma attraverso `storage/nova-backup-control`: stato, dischi e copie da mostrare, e le operazioni `Create`, `Adopt`, `BackUp`, `Restore`, `RestoreItem` e `Browse`. Una sola alla volta; ogni richiesta ha una risposta immediata, e un secondo thread lavora sui dischi. Il canale arriva solo alle Impostazioni.

Il programma ripristina in una cartella della cartella personale che l'utente non vede. Quando è completa, il gestore delle applicazioni la sposta in `Documenti/Ripristinati`. Se le Impostazioni sono già chiuse, la sposta all'accesso successivo.

Con i documenti torna anche l'archivio cifrato di [RustyVault](../apps/rustyvault.md), in `Password dalla copia.vault`. I dati delle altre applicazioni restano nella copia.

`Browse` legge l'elenco dei documenti di una copia. Poi `GetItem` ne restituisce una voce per volta, solo per la copia letta per ultima ([decisione 0214](../decisions/0214-un-file-dalle-copie.md)).

## Prove

Su Linux: ripristino di ogni copia, chiavi errate, ogni parte alterata, copie interrotte a ogni scrittura, nomi e contenuti non leggibili nell'archivio, percorsi che uscirebbero dalla cartella, elenchi lunghi, copie scadute.

In QEMU, scenario `std`: `userland/nova-backup-test` crea due copie, controlla, ripristina ed elimina in NOVA OS. Poi `cargo nova` apre lo stesso archivio su Linux con la sola chiave di recupero.

Sempre in QEMU, scenario `copie`: su un disco USB ext4 il programma fa una copia, elimina quella di 90 giorni prima e, dopo che il disco è stato tolto e ricollegato, non ne fa un'altra. Il disco si toglie subito dopo la copia, quando il programma può stare esaminando l'altro: si accorge comunque che è stato ricollegato. Poi l'archivio viene danneggiato, e il programma lo segnala. Alla fine Linux controlla il filesystem e ripristina i file con la sola chiave di recupero. Un secondo disco, senza archivio, resta identico.

Scenario `impostazioni-copie`: le stesse operazioni fatte da un utente, con mouse e tocco. L'utente ripristina una copia intera, poi ne sfoglia una e recupera un solo file. I documenti ripristinati coincidono con gli originali, che non cambiano.

## Limiti attuali

- I contenuti non sono compressi, e date dei file e collegamenti non si copiano.
- L'elenco di una copia sta tutto in memoria durante il ripristino, e mentre la si sfoglia.
- Un solo programma per volta può modificare un archivio.
- Un file modificato durante la copia può risultare in parte vecchio e in parte nuovo.
- Il disco deve essere ext4. Lo si può [preparare](dischi-esterni.md#preparare-un-disco) da NOVA OS.
- I dati delle applicazioni si copiano, ma dalle Impostazioni non si ripristinano ancora.
- Si copia solo la cartella personale, e se una copia automatica non riesce l'utente sente un suono e lo legge nelle Impostazioni, ma non riceve una notifica.
