# Supporto di installazione

Un supporto da cui il computer si avvia per [installare](installazione.md) NOVA OS o per [ripararlo](riparazione.md), senza usare nulla di ciò che si trova sugli altri dischi. Le scelte e i motivi sono nelle decisioni [0082](../decisions/0082-supporto-di-installazione.md), [0117](../decisions/0117-installazione-da-usb.md), [0215](../decisions/0215-installazione-guidata.md), [0216](../decisions/0216-riparazione-guidata.md), [0240](../decisions/0240-documenti-copiati-dal-supporto.md) e [0242](../decisions/0242-voce-sul-supporto.md).

**Va usato soltanto con dischi virtuali.** L'[installazione](#installazione-guidata) e la [riparazione](#riparazione-guidata) guidate sono provate solo in QEMU.

## Avvio

1. Il firmware avvia il kernel dal supporto. È lo stesso kernel del sistema installato, con un altro programma iniziale: `services/nova-rescue`.
2. `nova-rescue` avvia soltanto il gestore dei dispositivi e i driver dei dischi, compresi quelli USB. Rete, servizi e applicazioni non partono. Se il supporto contiene anche il servizio grafico, avvia prima quello, con i driver di schermo, tastiera e mouse.
3. Riconosce il supporto e consegna all'assistente i dischi. Se non è tra quelli interni lo cerca tra i dischi USB, per 20 secondi.
4. L'assistente fa il lavoro e chiude, chiedendo di riavviare o di fermarsi.

## Installazione guidata

`graphics/nova-setup` accompagna l'utente con mouse o tastiera:

1. **Benvenuto.** Si sceglie se installare o riparare. Si può cambiare la disposizione della tastiera, riavviare o spegnere.
2. **Scelta del disco.** Per ognuno dimensione e contenuto. Quelli troppo piccoli non si possono scegliere. Se lo spazio libero basta, la scelta iniziale è installare accanto a ciò che c'è; altrimenti il programma dice perché non si può.
3. **Riepilogo.** Che cosa verrà cancellato, che cosa resta e che cosa verrà creato. Se qualcosa va perso, il pulsante si attiva solo dopo una spunta.
4. **Installazione.** Una percentuale segue la copia. Non si può interrompere.
5. **Fine.** Si toglie il supporto e si riavvia. Se qualcosa non riesce, il programma dice se il disco è cambiato.

### Documenti cifrati

Nel riepilogo si può accendere **«Cifra documenti e applicazioni (sperimentale)»**. All'inizio è spento. In quel caso, prima di scrivere sul disco, il programma chiede altre tre cose:

1. **La frase** da scrivere a ogni accensione: almeno 12 caratteri, due volte.
2. **La chiave di recupero** da copiare su carta. È l'unico modo di aprire i dati se si dimentica la frase.
3. **La chiave riscritta,** per controllare la copia. Solo allora il pulsante installa.

Chi perde tutte e due perde i dati. Il sistema resta in chiaro, perché è uguale per tutti: si cifra ciò che è dell'utente. Vedere [Volumi cifrati](../storage/volumi-cifrati.md).

Fino alla conferma nessun disco viene scritto. Se tra il riepilogo e la conferma il disco è cambiato, il programma non scrive nulla e lo esamina di nuovo.

Lo schermo è sempre bloccato: il servizio grafico mostra soltanto l'assistente. Se si interrompe riparte, e l'assistente continua da dove era.

## Riparazione guidata

Dalla stessa finestra si rimette in funzione un'installazione che non si avvia, con le correzioni descritte in [Riparazione](riparazione.md):

1. **Scelta del disco.** Si possono scegliere solo quelli su cui si riconosce NOVA OS.
2. **Situazione.** Quale versione si avvia e se i documenti si aprono. Sotto ci sono soltanto le operazioni possibili in quel momento: se la tabella delle partizioni è danneggiata si corregge prima quella. I documenti si possono copiare in ogni caso, dopo aver scritto la frase se sono cifrati.
3. **Conferma.** Ogni correzione dice che cosa cambia e che cosa resta. Parte solo dopo la conferma, una alla volta, e poi il disco viene esaminato di nuovo.

| Operazione | Che cosa scrive |
|---|---|
| Apri i documenti cifrati | Nulla. Serve la frase, o la chiave di recupero, e poi si possono copiare e controllare |
| Copia i documenti | Nulla su questo disco. Li [copia su un disco USB](#copiare-i-documenti) |
| Correggi la tabella delle partizioni | La prima copia, dalla seconda |
| Controlla i documenti | Nulla. Se i problemi si correggono senza perdite, propone di farlo |
| Torna alla versione precedente | Quale versione si avvia |
| Reinstalla NOVA OS | Il sistema, nel posto della versione non in uso. Utenti, documenti e applicazioni restano |

**Da qui non si elimina nessun documento.** Se qualcosa non si può recuperare del tutto, si vede l'elenco e il disco resta com'è. Ciò che si legge si può copiare. Per decidere file per file si collega il disco a un altro computer con NOVA OS e si usa [RustyDisks](../apps/rustydisks.md).

### Copiare i documenti

Conviene farlo prima di riparare: il disco si legge soltanto, e non importa quanto è danneggiato.

1. Si collega un disco USB. Il programma mostra nome e spazio libero di quelli su cui può scrivere: FAT, exFAT ed ext4.
2. Copia i documenti di tutti gli utenti nella cartella nuova «Documenti di NOVA OS», poi li rilegge e li confronta. I file già presenti non cambiano.
3. Dice quanti file ha copiato e se qualcosa va controllato. L'elenco è in `Rapporto.txt`, nella stessa cartella. Poi il disco USB si può togliere.

- Se il disco USB viene tolto prima, la cartella si chiama ancora «Documenti di NOVA OS (incompleto)». La copia si può ripetere, e la nuova cartella ha un numero.
- Applicazioni e impostazioni del computer non si copiano. I file che hanno perso il nome sì, qualunque cosa siano.
- Se manca lo spazio si copia ciò che ci sta, e il programma lo dice.
- **I documenti copiati non sono protetti da una password,** nemmeno se sul disco del computer erano cifrati.

## Lettore dello schermo

**Ctrl+Sistema+Invio** accende o spegne la voce italiana, la stessa del sistema installato. Installazione e riparazione si possono così completare con la sola tastiera: Tab e Maiusc+Tab per spostarsi, Spazio o Invio per scegliere.

Quando si apre una schermata il lettore ne dice tutto il testo, compreso l'elenco di ciò che si cancella, e poi il componente a cui risponderebbe Invio. Usa le schede audio e le cuffie USB già riconosciute dal [servizio audio](../audio/suoni-di-sistema.md). Voce e servizio audio partono soltanto se qualcuno accende il lettore.

## Ciò che riceve l'assistente

| Risorsa | Accesso |
|---|---|
| Partizione del supporto con il sistema da installare | Sola lettura, imposta dal driver |
| Gli altri dischi interni, interi | Lettura e scrittura |
| Dischi USB, solo quando l'utente cerca dove copiare i documenti | Lettura e scrittura, fino alla fine della copia |

Il disco del supporto non compare mai tra quelli da modificare. Lo stesso vale per i dischi USB, che di solito contengono i file dell'utente: si usano soltanto per copiarci i documenti. Se ci sono due supporti si usa il primo, e il secondo si ignora. L'assistente riceve inoltre un ingresso allo schermo, e nient'altro: né dispositivi, né rete. Il servizio grafico non riceve i dischi.

Un errore ferma l'ambiente senza riprovare: un'operazione sui dischi la decide l'utente.

## Contenuto

Il supporto ha due partizioni: quella EFI, con loader, kernel e i programmi dell'ambiente, e quella con il sistema da installare. `boot/nova-install-medium` crea e legge la seconda:

| Posizione | Contenuto |
|---|---|
| Inizio | Descrizione in forma di testo: chiave pubblica, dimensioni, impronte dei due programmi seguenti, cartelle da creare |
| 1 MiB | Volume EFI con il programma che [sceglie la versione](versioni-del-sistema.md) |
| MiB successivo | Programma del primo settore, per i [computer senza UEFI](#computer-senza-uefi) |
| MiB successivo | Immagine firmata del sistema, la stessa degli aggiornamenti |

## Computer senza UEFI

Lo stesso supporto parte anche nei computer con il solo firmware tradizionale (BIOS), e può installare NOVA OS sul loro disco. Cambiano alcune cose, per i motivi della decisione [0362](../decisions/0362-installazione-senza-uefi.md):

- NOVA OS occupa tutto il disco. «Accanto a ciò che c'è» resta visibile, spento e con la spiegazione.
- Dopo l'installazione il supporto va tolto, oppure si sceglie il disco dal menu di avvio: molti di questi firmware provano un solo disco.
- C'è una sola versione del sistema: mancano gli aggiornamenti e «Torna alla versione precedente». Per una versione nuova si reinstalla dal supporto, che conserva i dati.
- Non c'è Secure Boot.

## Fiducia

L'immagine del sistema è firmata, ma la chiave per controllarla viene dal supporto stesso. La firma rivela quindi un supporto rovinato, non uno falsificato: chi prepara il supporto decide che cosa si installa. Lo stesso vale per kernel e assistente, finché manca Secure Boot.

## Prove

Su Linux: lettura di ogni parte, supporti rovinati, nomi di cartelle non ammessi. Per l'installazione guidata: nessuna scrittura senza conferma, spunta richiesta solo se si perde qualcosa e annullata tornando indietro, disco cambiato, disco troppo piccolo, supporto rovinato, schermo di 800x600 punti. Per la riparazione guidata: tabella corretta prima di tutto il resto, una conferma per ogni correzione, nessuna scrittura se si perderebbe qualcosa, disco cambiato. Per la copia dei documenti: tabella danneggiata, dischi con e senza partizioni, in exFAT ed ext4, interruzione a ogni scrittura, nessuna applicazione o impostazione tra i file copiati.

In QEMU, con il disco prima del supporto nell'ordine di avvio:

- `supporto`: il disco è vuoto, quindi parte il supporto. L'assistente installa NOVA OS e il computer si riavvia, questa volta dal disco.
- `installazione-guidata`: una persona usa mouse e tastiera. Un disco è troppo piccolo, l'altro contiene un'altra partizione: prima sceglie di conservarla, poi torna indietro e la cancella. Prima della conferma il servizio grafico si interrompe e riparte. Il computer si riavvia dal disco, e l'altro disco è ancora vuoto.
- `installazione-voce`: come sopra, con la sola tastiera e il lettore dello schermo. La scheda audio registra le frasi, che si confrontano con quelle attese.
- `installazione-cifrata`: una persona cifra i documenti, sbaglia una volta la frase e la chiave di recupero, installa e riavvia. Il computer chiede la frase, ne rifiuta una sbagliata, la cambia e lascia creare il primo utente. Sul disco non si legge nulla dei dati, che si aprono con la frase nuova e con la chiave di recupero, non più con la frase vecchia.
- `supporto-bios`: come `supporto-usb`, in un computer simulato del 2008, senza UEFI. Dopo l'installazione si passa al disco interno, come se una persona togliesse la chiavetta.
- `installazione-bios`: nello stesso computer, con mouse e tastiera, su un disco che contiene altro. Si può scegliere solo tutto il disco.
- `recupero-bios`: come `recupero`, nello stesso computer.
- `riparazione-guidata`: il disco ha perso tabella, stato, programma di scelta, sistema e la mappa dello spazio libero dei dati. Una persona copia i documenti su una chiavetta, corregge la tabella, controlla e corregge i documenti, poi reinstalla. Il computer si riavvia dal disco. L'altro sistema sullo stesso disco resta intatto, e l'altro disco è ancora vuoto. Sulla chiavetta ci sono il documento, il rapporto e il file che c'era prima.
- `riparazione-cifrata`: come `riparazione-guidata`, con i documenti cifrati. Una persona sbaglia la frase, poi scrive la chiave di recupero. Alla fine i documenti sono corretti, ancora cifrati e con la stessa frase.
- `supporto-usb`: come `supporto`, da una chiavetta. Un'altra chiavetta collegata non viene usata.
- `recupero`: il disco ha perso tabella, stato, programma di scelta e sistema, e le mappe dello spazio libero dei dati. L'assistente lo ripara e il computer si riavvia dal disco. L'altro sistema sullo stesso disco resta intatto.

## Limiti attuali

- Il lettore dello schermo va acceso con la sua scorciatoia: nessun suono avvisa che il computer è pronto. Una schermata con moltissime partizioni si legge solo in parte. Non è mai stato provato da chi ne ha bisogno, né su un computer fisico.
- I documenti si copiano tutti insieme e soltanto su un disco USB. Una copia iniziata non si può fermare, se non togliendo il disco USB. Le date dei file non si conservano.
- Con uno schermo più piccolo di 800x600 punti il pannello non entra.
- Il supporto è stato usato solo come disco simulato: su una chiavetta vera non è mai stato scritto.
- NOVA OS non si installa su un disco USB.
- L'assistente non sa quale disco sia quale, se non dalla dimensione e dal contenuto: modello e numero di serie non sono disponibili.
- Un disco che smette di rispondere durante il lavoro provoca un errore. L'operazione si può ripetere dopo un riavvio.
