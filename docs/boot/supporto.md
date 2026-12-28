# Supporto di installazione

Un supporto da cui il computer si avvia per [installare](installazione.md) NOVA OS o per [ripararlo](riparazione.md), senza usare nulla di ciò che si trova sugli altri dischi. Le scelte e i motivi sono nelle decisioni [0082](../decisions/0082-supporto-di-installazione.md), [0117](../decisions/0117-installazione-da-usb.md) e [0215](../decisions/0215-installazione-guidata.md).

**Va usato soltanto con dischi virtuali.** L'[installazione guidata](#installazione-guidata) è provata solo in QEMU. La riparazione è ancora affidata a un assistente di prova, che non chiede conferme.

## Avvio

1. Il firmware avvia il kernel dal supporto. È lo stesso kernel del sistema installato, con un altro programma iniziale: `services/nova-rescue`.
2. `nova-rescue` avvia soltanto il gestore dei dispositivi e i driver dei dischi, compresi quelli USB. Rete, servizi e applicazioni non partono. Se il supporto contiene anche il servizio grafico, avvia prima quello, con i driver di schermo, tastiera e mouse.
3. Riconosce il supporto e consegna all'assistente i dischi. Se non è tra quelli interni lo cerca tra i dischi USB, per 20 secondi.
4. L'assistente fa il lavoro e chiude, chiedendo di riavviare o di fermarsi.

## Installazione guidata

`graphics/nova-setup` accompagna l'utente con mouse o tastiera:

1. **Benvenuto.** Si può cambiare la disposizione della tastiera, riavviare o spegnere.
2. **Scelta del disco.** Per ognuno dimensione e contenuto. Quelli troppo piccoli non si possono scegliere. Se lo spazio libero basta, la scelta iniziale è installare accanto a ciò che c'è; altrimenti il programma dice perché non si può.
3. **Riepilogo.** Che cosa verrà cancellato, che cosa resta e che cosa verrà creato. Se qualcosa va perso, il pulsante si attiva solo dopo una spunta.
4. **Installazione.** Una percentuale segue la copia. Non si può interrompere.
5. **Fine.** Si toglie il supporto e si riavvia. Se qualcosa non riesce, il programma dice se il disco è cambiato.

Fino alla conferma nessun disco viene scritto. Se tra il riepilogo e la conferma il disco è cambiato, il programma non scrive nulla e lo esamina di nuovo.

Lo schermo è sempre bloccato: il servizio grafico mostra soltanto l'assistente. Se si interrompe riparte, e l'assistente continua da dove era.

## Ciò che riceve l'assistente

| Risorsa | Accesso |
|---|---|
| Partizione del supporto con il sistema da installare | Sola lettura, imposta dal driver |
| Gli altri dischi interni, interi | Lettura e scrittura |

Il disco del supporto non compare mai tra quelli da modificare. Lo stesso vale per tutti i dischi USB: di solito contengono i file dell'utente. Se ci sono due supporti si usa il primo, e il secondo si ignora. L'assistente riceve inoltre un ingresso allo schermo, e nient'altro: né dispositivi, né rete. Il servizio grafico non riceve i dischi.

Un errore ferma l'ambiente senza riprovare: un'operazione sui dischi la decide l'utente.

## Contenuto

Il supporto ha due partizioni: quella EFI, con loader, kernel e i programmi dell'ambiente, e quella con il sistema da installare. `boot/nova-install-medium` crea e legge la seconda:

| Posizione | Contenuto |
|---|---|
| Inizio | Descrizione in forma di testo: chiave pubblica, dimensioni, impronta del programma di scelta, cartelle da creare |
| 1 MiB | Volume EFI con il programma che [sceglie la versione](versioni-del-sistema.md) |
| MiB successivo | Immagine firmata del sistema, la stessa degli aggiornamenti |

## Fiducia

L'immagine del sistema è firmata, ma la chiave per controllarla viene dal supporto stesso. La firma rivela quindi un supporto rovinato, non uno falsificato: chi prepara il supporto decide che cosa si installa. Lo stesso vale per kernel e assistente, finché manca Secure Boot.

## Prove

Su Linux: lettura di ogni parte, supporti rovinati, nomi di cartelle non ammessi. Per l'installazione guidata: nessuna scrittura senza conferma, spunta richiesta solo se si perde qualcosa e annullata tornando indietro, disco cambiato, disco troppo piccolo, supporto rovinato, schermo di 800x600 punti.

In QEMU, con il disco prima del supporto nell'ordine di avvio:

- `supporto`: il disco è vuoto, quindi parte il supporto. L'assistente installa NOVA OS e il computer si riavvia, questa volta dal disco.
- `installazione-guidata`: una persona usa mouse e tastiera. Un disco è troppo piccolo, l'altro contiene un'altra partizione: prima sceglie di conservarla, poi torna indietro e la cancella. Prima della conferma il servizio grafico si interrompe e riparte. Il computer si riavvia dal disco, e l'altro disco è ancora vuoto.
- `supporto-usb`: come sopra, da una chiavetta. Un'altra chiavetta collegata non viene usata.
- `recupero`: il disco ha perso tabella, stato, programma di scelta e sistema, e le mappe dello spazio libero dei dati. L'assistente lo ripara e il computer si riavvia dal disco. L'altro sistema sullo stesso disco resta intatto.

## Limiti attuali

- L'installazione guidata non propone ancora la riparazione, e non ha il lettore dello schermo.
- Con uno schermo più piccolo di 800x600 punti il pannello non entra.
- Il supporto è stato usato solo come disco simulato: su una chiavetta vera non è mai stato scritto.
- NOVA OS non si installa su un disco USB.
- L'assistente non sa quale disco sia quale, se non dalla dimensione e dal contenuto: modello e numero di serie non sono disponibili.
- Un disco che smette di rispondere durante il lavoro provoca un errore. L'operazione si può ripetere dopo un riavvio.
