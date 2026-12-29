# 0266 — Applicazioni trascinate nel dock

- **Stato:** Approvata, seconda tappa del dock; i dettagli sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor, con il piano, il 28 dicembre 2026
- **Riferimenti:** [dock in tre parti](0265-dock-in-tre-parti.md), [launcher](0103-launcher-e-uscita.md), [ingrandimento](0254-ingrandimento-del-dock.md)

## Contesto

Per aggiungere un'applicazione al dock serviva la puntina del launcher; per riordinarle o toglierle serviva Edit Mode. Chi viene da altri sistemi prova prima a trascinare l'icona.

## Decisione

| Gesto | Effetto |
|---|---|
| Un'applicazione trascinata sul dock dall'elenco «Applicazioni», dal launcher o dalla seconda parte del dock | Le icone fanno posto e, lasciandola, resta fissata lì |
| Un'applicazione fissata trascinata lungo il dock | Cambia posto, senza Edit Mode |
| Un'applicazione fissata trascinata fuori dal dock | Compare «Togli dal dock». Lasciandola non è più fissata, ma resta installata e, se è aperta, passa alla seconda parte |
| Esc durante il trascinamento | Tutto torna com'era |
| Dodici applicazioni già fissate | Compare «Il dock è pieno» e non cambia nulla |
| Lasciata altrove, venendo da un elenco | Non cambia nulla |

«Applicazioni», le miniature e il Cestino non si trascinano. In Edit Mode vale il comportamento di prima.

L'elenco da cui si trascina resta aperto e fermo, così se ne aggiungono più d'una di seguito. Il dock accetta l'icona anche a 20 punti di distanza, per non chiedere precisione.

## Con le dita

Negli elenchi un dito che si muove subito fa scorrere, come prima. Se resta fermo 0,4 secondi e poi si muove, trascina. Nel dock, che non scorre, trascina subito.

## Chi muove l'icona

L'icona trascinata è una superficie della scrivania, `Place::Carried`. La sposta il servizio grafico, che la tiene sotto al puntatore o al primo dito: non aspetta la scrivania, e l'icona non resta indietro. Non riceve input.

Quando la mano si muove il servizio manda a barra e dock `EventKind::CarriedMoved`, la posizione rispetto a loro, e solo se è cambiata. Serve perché chi inizia un trascinamento riceve i movimenti nella propria superficie, che può non essere il dock. L'evento arriva solo alle superfici della scrivania e solo mentre trascina: nessuna applicazione lo riceve o può chiedere `Place::Carried`.

## Costo

Su Linux, nel contenitore di sviluppo e con uno schermo 3840×2160 al 200%, il servizio grafico sposta l'icona in 1 ms per immagine, al massimo 1,4 ms. Quando le icone fanno posto si aggiunge il ridisegno del dock, misurato nella [decisione 0265](0265-dock-in-tre-parti.md#costo): al massimo 4,5 ms. Il limite a 60 immagini al secondo è 16,7 ms.

## Alternative

- **Una superficie grande quanto lo schermo, disegnata dalla scrivania.** Nessuna modifica al protocollo, ma a ogni movimento si ridisegnerebbe l'intero schermo.
- **Trascinare con le dita senza attesa.** Negli elenchi lunghi non si potrebbe più scorrere.
- **Una conferma prima di togliere.** Si rimedia trascinandola di nuovo, quindi rallenterebbe senza proteggere nulla.

## Conseguenze

- Con la tastiera si usano ancora la puntina del launcher ed Edit Mode, che fanno le stesse cose.
- Il lettore dello schermo legge il nome dell'applicazione e la scritta accanto all'icona.
- Il protocollo del servizio grafico ha un posto e un evento in più. Nessuna modifica al kernel e nessuna libreria nuova.
- Dalle finestre di RustyFiles e RustyStore si trascina con la terza tappa, nella [decisione 0267](0267-trascinare-dalle-finestre.md).

## Verifica

Su Linux, prove di `nova-desktop`, `nova-window-manager`, `nova-ui` e `nova-preferences`. In QEMU lo scenario `dock` confronta ogni punto dello schermo: con il mouse un'applicazione entra dall'elenco, cambia posto, esce, e con Esc torna; con un dito una entra dall'elenco e una esce, con il dock di lato e il testo al 150%. Il 28 dicembre 2026 Il Señor ha provato questa tappa sul proprio computer, in una macchina virtuale, e l'ha confermata.
