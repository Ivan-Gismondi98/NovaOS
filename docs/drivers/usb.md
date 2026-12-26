# USB

`drivers/nova-usb-driver` gestisce un controller xHCI con le tastiere, i mouse e le tavolette collegati. Le scelte e i motivi sono nella decisione [0110](../decisions/0110-tastiere-e-mouse-usb.md).

Chi lo usa vede un solo [dispositivo di input](input.md), che comprende tutti quelli collegati al controller. Il servizio grafico non sa quindi quanti siano, né se arrivano dall'USB. **È stato provato solo con i dispositivi simulati da QEMU.**

| Libreria | Compito |
|---|---|
| `drivers/nova-xhci` | Registri, comandi e code del controller |
| `drivers/nova-usb` | Descrizioni con cui un dispositivo si presenta |
| `drivers/nova-hid` | Significato dei dati inviati da tastiere, mouse e tavolette |
| `drivers/nova-input-server` | Eventi in attesa e consegna al client, in comune con gli altri driver di input |

## Collegamento

1. Il contatto deve restare stabile per 100 ms, poi il driver ripristina la porta.
2. Il controller assegna al dispositivo un numero e un indirizzo.
3. Il driver legge identità e configurazione, e cerca le interfacce di input.
4. Per ognuna legge la descrizione dei dati, poi comincia a riceverli.

Nel frattempo gli altri dispositivi continuano a funzionare. Se un passo non riesce si ricomincia da capo; dopo più tentativi falliti il dispositivo viene ignorato finché non lo si ricollega. Il registro indica porta, produttore, modello e tipo, oppure il motivo del rifiuto.

Quando un dispositivo viene tolto, i tasti e i pulsanti che teneva premuti risultano rilasciati.

## Dati non affidabili

Un dispositivo USB può essere difettoso o ostile. Lunghezze, posizioni e quantità che dichiara sono controllate prima dell'uso, e ciò che supera i limiti fa rifiutare il dispositivo. Con l'[isolamento della memoria](../kernel/dispositivi.md#isolamento-della-memoria) il controller raggiunge solo quella del suo driver.

Questo non impedisce a un dispositivo di presentarsi come tastiera e di scrivere al posto dell'utente.

## Prove

Su Linux: descrizioni complete, troncate e con ogni byte alterato; dati di tastiere, mouse e tavolette; code del controller che si riempiono e ricominciano.

In QEMU:

- `usb`: 105 tasti, uno per uno; mouse e rotellina; mouse tolto con un pulsante premuto; tavoletta e tastiera collegate a sistema acceso; un concentratore, rifiutato; driver chiuso e riavviato;
- `interazione-usb`: le [finestre](../display/finestre.md) usate con tastiera e mouse USB nel sistema completo.

## Limiti attuali

- Servono interrupt MSI-X. I controller che offrono solo MSI non funzionano.
- Se un controller non può essere ripristinato, dopo un guasto del driver resta spento fino al riavvio del computer.
- I dispositivi dietro un concentratore, anche interno, non vengono riconosciuti.
- Le spie della tastiera non si accendono e gli schermi tattili sono ignorati.
- Se due tastiere hanno lo stesso tasto premuto, il rilascio sulla prima vale per entrambe.
- Mancano dischi, audio e ogni altro tipo di dispositivo USB.
