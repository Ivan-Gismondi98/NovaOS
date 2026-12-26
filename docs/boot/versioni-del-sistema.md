# Versioni del sistema

Il disco contiene due posti per il sistema, A e B. Una nuova versione va nel posto che non si usa: se non riesce ad avviarsi, il computer torna da solo a quella precedente. Le scelte e i motivi sono nelle decisioni [0065](../decisions/0065-versioni-del-sistema.md) e [0066](../decisions/0066-installazione-delle-versioni.md).

**Per ora funziona solo nei dischi preparati per QEMU:** NOVA OS non si installa ancora su un computer.

| Parte | Compito |
|---|---|
| `boot/nova-boot-slots` | Regole e stato salvato sul disco, provati su Linux |
| `boot/nova-boot-selector` | Primo programma avviato dal firmware: sceglie la versione e ne avvia il loader |
| `services/nova-system` | Riconosce la versione in esecuzione e la conferma |
| `boot/nova-system-image` | Immagine firmata di una versione e regole per installarla, provate su Linux |
| `services/nova-update-service` | Servizio `aggiornamenti`, che scrive la nuova versione nel posto libero |
| `services/nova-update-client` | Accesso al servizio per la sessione |

## Disco

| Partizione | Contenuto |
|---|---|
| EFI | `nova-boot-selector`, che gli aggiornamenti non modificano |
| Stato | Due copie dello stato, scritte a turno |
| Avvio A e B | Loader, kernel e programmi caricati con esso |
| Sistema A e B | Cartelle `servizi`, `programmi`, `sfondi`, `suoni` e `aggiornamenti`, con la chiave di chi firma |
| Dati | Utenti, applicazioni, permessi, segreti e registro |

I dati non dipendono dalla versione, quindi tornare indietro non li tocca. Una versione nuova non deve perciò renderli illeggibili a quella precedente.

Il volume della versione in uso è in sola lettura: lo garantisce il driver del disco, qualunque programma chieda di scrivere. Resta quindi identico, byte per byte, all'immagine firmata da cui proviene.

Lo stato indica la versione attiva e, per ogni posto, partizioni, numero e condizione: vuoto, in prova, confermato o fallito.

## Avvio

```text
firmware ── nova-boot-selector ── Limine del posto scelto ── kernel ── nova-system
                  │                                                        │
                  └── conta il tentativo                                   └── conferma la versione
```

1. Se una versione è in prova e ha ancora tentativi, il programma di scelta ne toglie uno, lo scrive sul disco e la avvia. Ne ha 2.
2. Altrimenti avvia quella attiva. Se il loader manca, prova l'altra versione confermata.
3. Il kernel comunica a `nova-system` da quale partizione è stato caricato.
4. Una versione in prova viene confermata quando identità, permessi e segreti rispondono, la cartella di un utente si può aprire e il programma della sessione si può caricare.
5. Se invece qualcosa si interrompe, il computer si riavvia subito.

Il tentativo è già contato prima dell'avvio: conta anche se il computer si blocca o si spegne. Un'interruzione mentre si scrive lo stato lascia quello precedente.

## Installazione

1. Un amministratore ripete la password e ottiene un biglietto monouso, che dà cinque minuti per cominciare.
2. Il servizio controlla la firma dell'intestazione. Rifiuta le versioni non successive a quella attiva e quelle che non entrano nelle partizioni.
3. Il posto libero diventa vuoto: da qui in poi non si può avviare finché l'installazione non è completa.
4. Ogni blocco da 1 MiB viene confrontato con la sua impronta, scritto e riletto. Quelli vuoti non fanno parte dell'immagine.
5. Alla fine la versione risulta in prova. Entra in uso dal riavvio successivo.

Il servizio riceve solo tre partizioni: lo stato e le due del posto libero. Non può raggiungere la versione in uso, i dati o il programma di scelta. Non installa nulla finché la versione in esecuzione non è confermata.

Il riavvio lo può chiedere soltanto il programma di accesso, quando nessuna sessione è aperta. I servizi si chiudono prima, nell'ordine normale.

## Prove

Su Linux: ogni passaggio tra versioni, la scrittura interrotta in ogni byte e ogni bit alterato; immagini alterate, incomplete, troppo grandi o meno recenti.

In QEMU, dal firmware in poi:

- `versione-nuova`: la nuova versione supera la prova e diventa quella attiva;
- `versione-errata`: alla nuova versione manca un servizio. Dopo due tentativi parte quella precedente, e un suono lo segnala;
- `versione-fallita`: agli avvii successivi il fallimento non si segnala di nuovo;
- `aggiornamento`: un amministratore installa un'immagine firmata, dopo che due alterate sono state rifiutate. Il computer si riavvia, prova la nuova versione e la conferma.

Alla fine Linux controlla stato, volumi e registro.

## Limiti attuali

- L'immagine arriva da un file: mancano la ricerca e il download delle nuove versioni, e il programma per l'utente.
- Le immagini le prepara solo la prova `aggiornamento`, con una chiave pubblica. Chiave definitiva e strumento di pubblicazione arriveranno con l'installazione su computer.
- Se si blocca il kernel, o se il programma iniziale rinuncia prima di leggere lo stato, il computer va riavviato a mano.
- La firma non viene controllata all'avvio: chi può scrivere sul disco può sostituire il sistema. Serve Secure Boot.
- Gli aggiornamenti non sostituiscono il programma di scelta.
- Un errore che compare dopo la conferma non fa tornare indietro.
- Sono previsti solo dischi con settori da 512 byte.
