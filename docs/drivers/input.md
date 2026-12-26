# Tastiere, mouse e schermi tattili

Un dispositivo di input invia eventi: tasti, pulsanti, movimenti, posizioni, rotellina e dita. Chi li riceve parla sempre lo stesso protocollo, `drivers/nova-input`, qualunque sia il driver. `drivers/nova-input-driver` serve i dispositivi virtuali VirtIO di QEMU, i cui eventi sono tradotti da `drivers/nova-evdev`; `drivers/nova-usb-driver` serve quelli [USB](usb.md). La consegna al client è in comune, in `drivers/nova-input-server`. I programmi usano `drivers/nova-input-client`. Le scelte e i motivi sono nella decisione [0057](../decisions/0057-dispositivi-di-input.md).

Il driver non conosce finestre, disposizione della tastiera né gesti: spettano al servizio grafico, che è l'unico a raggiungerlo: vedere [Finestre](../display/finestre.md#input). Un'applicazione non deve mai ricevere questo canale, perché vedrebbe tutto ciò che l'utente scrive. Nessun dispositivo fisico è stato provato.

## Uso

| Richiesta | Effetto |
|---|---|
| `DESCRIBE` | Indica che cosa può inviare il dispositivo e quante dita riconosce |
| `OPEN` | Fa ricevere gli eventi da questo momento, e restituisce l'evento del sistema che avvisa |
| `READ` | Restituisce subito gli eventi in attesa, fino a 42 |

**Prima leggere, poi attendere.** L'avviso arriva quando la fila passa da vuota a non vuota. Si legge finché la risposta non è vuota, poi si attende. Un avviso può riferirsi a eventi già letti.

**Eventi.** Ognuno porta l'istante dell'orologio monotono in cui è arrivato al driver, e non quello della lettura. Quelli avvenuti insieme, come un movimento e un clic, hanno lo stesso istante e solo l'ultimo ha `is_last`. I movimenti precedono i pulsanti, quindi un clic vale nella nuova posizione.

**Valori.** I tasti hanno il codice fisico della pagina 7 delle tabelle USB HID. Le posizioni vanno da 0 a 65535 sull'intera superficie, qualunque sia la precisione del dispositivo. Uno scatto della rotellina vale 120, e i valori positivi mostrano ciò che sta a destra e in basso. La ripetizione dei tasti non arriva.

**Eventi persi.** Il driver conserva 512 eventi. Se il client tarda di più riceve `Lost` dopo gli eventi ancora interi: tasti e pulsanti vanno considerati rilasciati e le dita alzate.

**Un solo destinatario.** Gli altri client ricevono `BUSY`. Chi subentra non viene a sapere nulla di ciò che è accaduto prima, nemmeno il rilascio di un tasto premuto per il precedente.

## Prove

Su Linux: ogni tasto ha un solo codice, eventi completi e alterati, gruppi, fila piena, dita che si alzano e si riabbassano, posizioni impossibili.

In QEMU, scenario `input`. Mentre la macchina è accesa, `cargo nova` aziona quattro dispositivi e NOVA OS controlla ogni evento:

- 105 tasti, uno per uno, nell'ordine e con istanti che non tornano indietro;
- due tasti a 400 ms di distanza letti un secondo dopo: gli istanti sono quelli originali;
- mille eventi a un client lento, che viene a sapere della perdita e riceve i successivi;
- un nuovo client mentre due tasti sono premuti;
- mouse con cinque pulsanti e rotellina, tavoletta, due dita insieme su uno schermo tattile.

## Limiti attuali

- Le spie della tastiera, come quella di Bloc Maiusc, non si accendono.
- Mancano i tasti multimediali che non fanno parte della pagina 7, come quelli di riproduzione.
- QEMU scarta un gruppo di cambiamenti se il driver non ha lasciato abbastanza posti, e non lo comunica. Il driver lo suppone quando ne restano pochi, e in quel caso segnala una perdita; un solo gruppo con più di 64 cambiamenti sparirebbe senza avviso.
- Pressione, inclinazione della penna e dimensione delle dita vengono ignorate.
- I dispositivi VirtIO e i controller USB si cercano solo all'avvio. Tastiere e mouse USB si possono invece collegare in qualsiasi momento.
