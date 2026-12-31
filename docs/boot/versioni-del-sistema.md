# Versioni del sistema

Il disco contiene due posti per il sistema, A e B. Una nuova versione va nel posto che non si usa: se non riesce ad avviarsi, il computer torna da solo a quella precedente. Le scelte e i motivi sono nelle decisioni [0065](../decisions/0065-versioni-del-sistema.md), [0066](../decisions/0066-installazione-delle-versioni.md) e [0119](../decisions/0119-ricerca-delle-versioni.md).

Vale per x86-64 e per [ARM64](../kernel/arm64.md#installazione-e-versioni).

**Per ora funziona solo nei dischi preparati per QEMU:** NOVA OS non si installa ancora su un computer.

| Parte | Compito |
|---|---|
| `boot/nova-boot-slots` | Regole e stato salvato sul disco, provati su Linux |
| `boot/nova-boot-selector` | Primo programma avviato dal firmware: sceglie la versione e ne avvia il loader |
| `services/nova-system` | Riconosce la versione in esecuzione e la conferma |
| `boot/nova-system-image` | Immagine firmata di una versione e regole per installarla, provate su Linux |
| `services/nova-update-service` | Servizio `aggiornamenti`, che scrive la nuova versione nel posto libero |
| `services/nova-update-client` | Accesso al servizio per la sessione |
| `services/nova-update-downloader` | Ricerca e scaricamento delle nuove versioni, provati su Linux |
| `services/nova-update-search` | Programma della sessione che cerca una volta al giorno, se l'utente lo vuole |
| `services/nova-update-search-control` | Messaggi con cui Impostazioni e scrivania lo comandano |

## Disco

| Partizione | Contenuto |
|---|---|
| EFI | `nova-boot-selector`, che gli aggiornamenti non modificano |
| Stato | Due copie dello stato, scritte a turno |
| Avvio A e B | Loader, kernel e programmi caricati con esso |
| Sistema A e B | Cartelle `servizi`, `programmi`, `sfondi`, `suoni`, `voce` e `aggiornamenti`, con la chiave di chi firma |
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

### Avvio protetto

Con Secure Boot ogni passaggio controlla il successivo. Per ora vale **solo in QEMU, con chiavi di prova**, nello scenario `avvio-protetto`: decisione [0280](../decisions/0280-avvio-protetto.md).

1. Il firmware controlla la firma del programma di scelta, e poi quella di Limine nel posto scelto. Se la seconda non va bene parte l'altra versione.
2. Limine controlla l'impronta della propria configurazione, che è scritta nel programma firmato.
3. La configurazione contiene l'impronta del kernel e di ogni modulo. Se una manca o non corrisponde, Limine si ferma.

4. La configurazione contiene anche l'impronta del volume del sistema: vedere [qui sotto](#volume-controllato).

Lo stato non è firmato: chi scrive sul disco può scegliere quale delle due versioni firmate parte.

### Volume controllato

Il servizio dei file controlla ogni blocco del volume del sistema prima di usarlo, su qualunque disco con due versioni: decisione [0331](../decisions/0331-volume-del-sistema-controllato.md).

```text
configurazione di avvio ── impronta dell'elenco ── elenco alla fine del volume ── blocchi da 64 KiB
```

- Ciò che non corrisponde non si può leggere, e il registro scrive `Volume del sistema alterato` con il numero del blocco.
- Una versione in prova con il volume alterato non viene confermata: il computer torna a quella precedente.
- Senza Secure Boot protegge dai guasti del disco, non da chi può riscrivere anche la configurazione.

## Ricerca e scaricamento

Le nuove versioni stanno in una cartella pubblicata da un server HTTP qualsiasi:

| File | Contenuto |
|---|---|
| `versione.nova` | Annuncio: numero della versione più recente, scadenza, byte dell'immagine e firma |
| `sistema-1.2.3.nova` | Immagine della versione annunciata |
| `versione-arm64.nova`, `sistema-1.2.3-arm64.nova` | Le stesse cose per i processori ARM64 |

1. Il programma scarica l'annuncio e ne controlla la firma, con la stessa chiave delle immagini. Se è scaduto non lo usa.
2. Se la versione è successiva a quella attiva, la propone.
3. Dell'immagine legge prima l'intestazione: firma, versione, processore e lunghezza devono corrispondere all'annuncio.
4. Consegna il resto al servizio `aggiornamenti` man mano che arriva, senza conservarne una copia.
5. Se la connessione si interrompe ne apre un'altra e chiede solo il resto: quattro tentativi, dopo 1, 2, 4 e 8 secondi, contati da capo ogni volta che arriva almeno 1 MiB. Poi annulla.

Il server può rispondere che un file è a un altro indirizzo, come fa GitHub Releases: vedere [Archivi](../apps/archivi.md#come-si-scarica).

Il programma non ha alcun potere sul sistema: il servizio ripete tutti i controlli descritti qui sotto.

La scadenza serve contro chi controlla la rete e ripropone un vecchio annuncio per nascondere una correzione: dopo quella data la ricerca segnala un errore, invece di dire che il sistema è aggiornato.

### Ogni giorno

`ricerca-aggiornamenti` lavora in secondo piano mentre la sessione è aperta. Finché l'utente non accetta non contatta nessuno. Poi cerca un giorno dopo l'ultima ricerca riuscita; dopo un errore riprova da sola, con attese da un minuto a un'ora.

Le Impostazioni e la scrivania ne leggono lo stato: scelta, ultima ricerca, versione trovata, byte scaricati ed esito. Possono anche cercare subito, installare con il biglietto di un amministratore e interrompere. Scelta e versione trovata restano in `aggiornamenti/ricerca.txt`, tra i dati dell'utente che i suoi programmi non vedono.

Indirizzo e chiave stanno in `programmi/aggiornamenti.txt`, nel volume del sistema: `https://… chiave`. Oggi il file manca, quindi la ricerca è spenta per tutti. Scelte e motivi: decisioni [0235](../decisions/0235-ricerca-giornaliera.md) e [0253](../decisions/0253-domanda-e-avviso-sulle-nuove-versioni.md).

## Preparare una versione

```bash
cargo nova release <cartella> --version 1.2.3 --key <file>
```

La cartella contiene poi l'immagine, l'annuncio e `licenze.txt`, con l'inventario e i testi delle licenze di tutte le librerie. Il comando **non pubblica nulla**. Si rifiuta di firmare:

- con la chiave di prova, che è nel codice e quindi la conoscono tutti;
- finché la [licenza di NOVA OS](../../LICENSES/README.md) non è scelta;
- un file di 2 GiB o più, il limite di GitHub Releases.

L'annuncio vale 90 giorni. Ripetendo il comando sulla stessa cartella si rinnova soltanto quello, senza toccare l'immagine. Con `--test` al posto di `--key` si prepara una versione di prova, da non pubblicare.

Alcune librerie non contengono il testo della propria licenza: il comando le elenca, e va aggiunto a mano prima di pubblicare.

## Installazione

1. Un amministratore ripete la password e ottiene un biglietto monouso, che dà cinque minuti per cominciare.
2. Il servizio controlla la firma dell'intestazione. Rifiuta le immagini per un altro processore, le versioni non successive a quella attiva e quelle che non entrano nelle partizioni.
3. Il posto libero diventa vuoto: da qui in poi non si può avviare finché l'installazione non è completa.
4. Ogni blocco da 1 MiB viene confrontato con la sua impronta, scritto e riletto. Quelli vuoti non fanno parte dell'immagine.
5. Alla fine la versione risulta in prova. Entra in uso dal riavvio successivo.

Il servizio riceve solo tre partizioni: lo stato e le due del posto libero. Non può raggiungere la versione in uso, i dati o il programma di scelta. Non installa nulla finché la versione in esecuzione non è confermata.

Il riavvio lo può chiedere soltanto il programma di accesso, quando nessuna sessione è aperta. I servizi si chiudono prima, nell'ordine normale.

L'utente la chiede dalla pagina [Aggiornamenti](../apps/impostazioni.md#aggiornamenti) delle Impostazioni, che legge il file scelto e lo passa al servizio.

## Prove

Su Linux: annunci scaduti, alterati o interrotti e immagini diverse da quella annunciata; ogni passaggio tra versioni, la scrittura interrotta in ogni byte e ogni bit alterato; immagini alterate, incomplete, troppo grandi o meno recenti.

In QEMU, dal firmware in poi:

- `versione-nuova`: la nuova versione supera la prova e diventa quella attiva;
- `versione-errata`: alla nuova versione manca un servizio. Dopo due tentativi parte quella precedente, e un suono lo segnala;
- `versione-danneggiata`: il kernel della nuova versione è incompleto. Con il [caricatore di NOVA OS](protocollo-di-avvio.md#caricatore-in-prova) parte subito quella precedente, senza riavviare il computer. Limine invece si ferma;
- `avvio-protetto`: con Secure Boot il firmware rifiuta un programma di scelta non firmato, firmato da altri o alterato, e un Limine alterato, al posto del quale parte l'altra versione. Limine rifiuta configurazione, kernel e moduli alterati. Il disco intatto si avvia e la nuova versione viene confermata;
- `versione-fallita`: agli avvii successivi il fallimento non si segnala di nuovo;
- `aggiornamento`: un amministratore installa un'immagine firmata, dopo che due alterate sono state rifiutate. Il computer si riavvia, prova la nuova versione e la conferma;
- `impostazioni-aggiornamenti`: la stessa installazione fatta da una persona nelle finestre, con un file scelto tra i documenti;
- `impostazioni-ricerca`: domanda al primo accesso, avviso e installazione dalla rete, con un server che sta fuori dalla rete locale;
- `aggiornamento-rete`: la nuova versione viene trovata e scaricata da un server, che interrompe la connessione a metà; lo scaricamento riprende da lì. Comprende il consenso alla ricerca giornaliera, la scelta conservata e lo scaricamento interrotto dall'utente. Poi la versione viene installata e provata allo stesso modo.

Alla fine Linux controlla stato, volumi e registro.

## Limiti attuali

- La ricerca giornaliera non si può ancora accendere: mancano la domanda al primo avvio, la scelta nelle Impostazioni e il server, che sarà [GitHub Releases](../decisions/0234-scaricamento-da-github.md). Intanto una nuova versione si installa da un file.
- Uscendo o spegnendo il computer durante uno scaricamento si ricomincia da capo.
- Mancano la chiave definitiva e la licenza: finora esistono solo versioni di prova.
- Se si blocca il kernel, o se il programma iniziale rinuncia prima di leggere lo stato, il computer va riavviato a mano.
- Fuori dalle prove `avvio-protetto` e `rustysecurity-protetto` Secure Boot è spento: chi può scrivere sul disco può sostituire il sistema, impronte comprese. Mancano la chiave definitiva e la firma delle versioni pubblicate.
- Gli aggiornamenti non sostituiscono il programma di scelta.
- Un errore che compare dopo la conferma non fa tornare indietro.
- `cargo nova release` prepara solo versioni per x86-64.
- Sono previsti solo dischi con settori da 512 byte.
