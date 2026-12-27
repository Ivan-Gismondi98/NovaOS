# Supporto di installazione

Un supporto da cui il computer si avvia per [installare](installazione.md) NOVA OS o per [ripararlo](riparazione.md), senza usare nulla di ciò che si trova sugli altri dischi. Le scelte e i motivi sono nelle decisioni [0082](../decisions/0082-supporto-di-installazione.md) e [0117](../decisions/0117-installazione-da-usb.md).

**Manca il programma per l'utente:** al suo posto c'è un assistente di prova, che non chiede conferme e lavora solo in QEMU. Va usato soltanto con dischi virtuali.

## Avvio

1. Il firmware avvia il kernel dal supporto. È lo stesso kernel del sistema installato, con un altro programma iniziale: `services/nova-rescue`.
2. `nova-rescue` avvia soltanto il gestore dei dispositivi e i driver dei dischi, compresi quelli USB. Rete, servizi e applicazioni non partono.
3. Riconosce il supporto e consegna all'assistente i dischi. Se non è tra quelli interni lo cerca tra i dischi USB, per 20 secondi.
4. L'assistente fa il lavoro e chiude, chiedendo di riavviare o di fermarsi.

## Ciò che riceve l'assistente

| Risorsa | Accesso |
|---|---|
| Partizione del supporto con il sistema da installare | Sola lettura, imposta dal driver |
| Gli altri dischi interni, interi | Lettura e scrittura |

Il disco del supporto non compare mai tra quelli da modificare. Lo stesso vale per tutti i dischi USB: di solito contengono i file dell'utente. Se ci sono due supporti si usa il primo, e il secondo si ignora. L'assistente non riceve altro: né dispositivi, né rete.

Un errore ferma l'ambiente senza riprovare: un'operazione sui dischi la decide l'utente.

## Contenuto

Il supporto ha due partizioni: quella EFI, con loader, kernel e i sei programmi dell'ambiente, e quella con il sistema da installare. `boot/nova-install-medium` crea e legge la seconda:

| Posizione | Contenuto |
|---|---|
| Inizio | Descrizione in forma di testo: chiave pubblica, dimensioni, impronta del programma di scelta, cartelle da creare |
| 1 MiB | Volume EFI con il programma che [sceglie la versione](versioni-del-sistema.md) |
| MiB successivo | Immagine firmata del sistema, la stessa degli aggiornamenti |

## Fiducia

L'immagine del sistema è firmata, ma la chiave per controllarla viene dal supporto stesso. La firma rivela quindi un supporto rovinato, non uno falsificato: chi prepara il supporto decide che cosa si installa. Lo stesso vale per kernel e assistente, finché manca Secure Boot.

## Prove

Su Linux: lettura di ogni parte, supporti rovinati, nomi di cartelle non ammessi.

In QEMU, con il disco prima del supporto nell'ordine di avvio:

- `supporto`: il disco è vuoto, quindi parte il supporto. L'assistente installa NOVA OS e il computer si riavvia, questa volta dal disco.
- `supporto-usb`: come sopra, da una chiavetta. Un'altra chiavetta collegata non viene usata.
- `recupero`: il disco ha perso tabella, stato, programma di scelta e sistema, e le mappe dello spazio libero dei dati. L'assistente lo ripara e il computer si riavvia dal disco. L'altro sistema sullo stesso disco resta intatto.

## Limiti attuali

- Mancano il programma per l'utente, la scelta del disco e quella tra installazione e riparazione.
- Il supporto è stato usato solo come disco simulato: su una chiavetta vera non è mai stato scritto.
- NOVA OS non si installa su un disco USB.
- L'assistente non sa quale disco sia quale, se non dalla dimensione e dal contenuto: modello e numero di serie non sono disponibili.
- Un disco che smette di rispondere durante il lavoro provoca un errore. L'operazione si può ripetere dopo un riavvio.
