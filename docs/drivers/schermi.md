# Schermi

Una scheda grafica porta immagini su uno o più schermi. Chi la usa parla sempre lo stesso protocollo, `drivers/nova-screen`, qualunque sia il driver. Oggi ne esiste uno, `drivers/nova-screen-driver`, per la scheda virtuale VirtIO di QEMU. I programmi usano `drivers/nova-screen-client`. Le scelte e i motivi sono nella decisione [0055](../decisions/0055-schermi.md).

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

## Limiti attuali

- Al massimo quattro schermi per scheda e immagini di 8192 punti per lato.
- Nessuna scelta della frequenza o della profondità di colore, nessun calcolo in tre dimensioni.
- La risposta indica che la zona è stata presa dalla scheda, non l'istante in cui lo schermo la mostra: VirtIO non lo comunica.
- Nessun servizio del sistema completo usa ancora gli schermi.
