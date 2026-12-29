# Schermi

Una scheda grafica porta immagini su uno o più schermi. Chi la usa parla sempre lo stesso protocollo, `drivers/nova-screen`, qualunque sia il driver. I driver oggi sono due:

| Driver | Uso |
|---|---|
| `drivers/nova-screen-driver` | Scheda virtuale VirtIO di QEMU |
| `drivers/nova-boot-screen-driver` | Riserva: lo schermo preparato dal firmware, per le schede senza un driver proprio |

La parte comune dei driver è in `drivers/nova-screen-server`; i programmi usano `drivers/nova-screen-client`. Le scelte e i motivi sono nelle decisioni [0055](../decisions/0055-schermi.md) e [0056](../decisions/0056-schermo-del-firmware.md).

Il driver non disegna e non conosce le finestre: spettano al servizio grafico, che è l'unico a raggiungerlo. Un'applicazione non deve mai ricevere questo canale. Nessuna scheda fisica è supportata.

## Uso

| Richiesta | Effetto |
|---|---|
| `Describe` | Descrive uno schermo: dimensione consigliata, frequenza, misure fisiche |
| `Open` | Ottiene tutti gli schermi e un evento, segnalato quando una descrizione cambia |
| `Attach` | Mostra subito un'immagine in memoria condivisa, al posto della precedente |
| `Show` | Aggiorna una zona dalla stessa memoria |
| `Detach` | Spegne lo schermo e lascia la memoria |
| `SetCursor`, `MoveCursor`, `HideCursor` | Immagine, posizione e scomparsa del puntatore, che la scheda sovrappone da sola |

**Punti.** 32 bit ciascuno: blu, verde, rosso e un byte ignorato. Righe consecutive, senza spazi. Nel puntatore, 64 per 64 punti, l'ultimo byte è l'opacità, già applicata ai colori.

**Una sola immagine basta.** Ciò che si disegna in memoria non compare finché non lo si chiede con `Show`. Dopo la risposta la memoria si può modificare di nuovo.

**Cambio di dimensione.** L'evento avvisa, `Describe` dà la nuova dimensione. Il client prepara una memoria adatta e la collega: fino a quel momento resta visibile l'immagine precedente.

**Un solo proprietario.** Gli altri client ricevono `BUSY` e possono solo leggere le descrizioni. Quando il canale si chiude gli schermi si spengono e tornano liberi, poco dopo.

## Scelta della scheda

`drivers/nova-gpu-manager` è il primo nucleo del NOVA GPU Manager. `nova-system` lo usa per scegliere: prima una scheda con un driver del suo modello, poi una con lo schermo preparato dal firmware. Entrambi i driver partono all'avvio. Se quello in uso viene abbandonato, dopo troppi guasti, il servizio grafico riceve l'altro e le finestre continuano lì. I motivi sono nella decisione [0087](../decisions/0087-gpu-manager.md).

## Schermo del firmware

Se nessun driver riconosce il modello della scheda, il gestore dei dispositivi avvia quello di riserva. Copia le immagini in quella lasciata dal firmware, senza toccare la scheda.

- Dimensione e frequenza sono quelle scelte all'avvio e non cambiano; la frequenza non si conosce.
- Il puntatore va disegnato nell'immagine: `has_cursor` è falso.
- C'è un solo schermo. Di un'immagine più grande si vede l'inizio; attorno a una più piccola resta il nero.
- Ogni zona viene copiata dal processore: costa più che con un driver vero.

Il kernel offre lo schermo solo a chi usa la scheda senza poterle far raggiungere la memoria, con `MapScreen`, e finché nessuno l'ha ripristinata. Il driver lo prende alla prima immagine ricevuta: fino ad allora possono comparirvi i [messaggi del kernel](../kernel/hal.md#messaggi-sullo-schermo).

## Sicurezza

- La scheda raggiunge solo le immagini collegate, e solo in lettura se l'handle non consente altro: `nova-screen-client` ne cede sempre uno così. Con l'[isolamento della memoria](../kernel/dispositivi.md#isolamento-della-memoria) lo garantisce l'hardware.
- Il driver controlla dimensioni e zone prima di passarle alla scheda.
- Il puntatore si copia nella memoria del driver.

## Prove

Su Linux: messaggi completi, troncati e impossibili, zone fuori dall'immagine, dati EDID corretti e alterati.

In QEMU, scenario `schermo`. Mentre la macchina è accesa, `cargo nova` rilegge gli schermi e ne confronta ogni punto:

- un'immagine di 1280x800, una 4K e una sola zona aggiornata: il resto non cambia;
- cambi di dimensione a macchina accesa e un secondo schermo collegato mentre il primo è in uso;
- immagine, punto attivo e posizioni del puntatore, anche da uno schermo all'altro;
- richieste errate, client senza gli schermi, schermi lasciati e ripresi;
- driver sostituito: quello nuovo riprende con la stessa memoria.

In QEMU, scenario `schermo-avvio`, con una scheda VGA. Il kernel rilegge la memoria video e ne confronta ogni punto:

- immagini grandi come lo schermo, più piccole e più grandi, zone, richieste errate;
- driver sostituito senza perdere lo schermo, che diventa nero quando il client lo lascia.

In QEMU, scenario `schermo-riserva`, con due schede: quella con il driver proprio si guasta appena la si usa. Dopo cinque tentativi il sistema passa all'altra, e le finestre si usano normalmente.

## Limiti attuali

- Al massimo quattro schermi per scheda e immagini di 8192 punti per lato.
- Nessuna scelta della frequenza o della profondità di colore, nessun calcolo in tre dimensioni.
- La risposta indica che la zona è stata presa dalla scheda, non l'istante in cui lo schermo la mostra: VirtIO non lo comunica.
- Lo schermo del firmware è provato solo con la scheda VGA di QEMU, che non prevede il ripristino, e solo con i colori nell'ordine consueto. Gli altri ordini sono provati su Linux.
- Nel sistema completo gli schermi sono usati dal [servizio grafico](../display/finestre.md), provato solo con schede virtuali.
- Si usa una scheda alla volta. Se è l'unica e il suo driver viene abbandonato, lo schermo resta spento.
