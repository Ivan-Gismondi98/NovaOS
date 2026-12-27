# RustyMonitor

Mostra quanto lavorano il computer e ogni applicazione aperta, e permette di fermarne una che non risponde. Le scelte e i motivi sono nella [decisione 0154](../decisions/0154-rustymonitor.md).

![RustyMonitor in NOVA OS: processore e memoria di ogni applicazione, e la domanda prima di fermarne una](../design/prototipo/nova-os-monitor.jpg)

*Schermate reali in QEMU, affiancate.*

## Uso

| Parte | Che cosa mostra |
|---|---|
| Processore | Quanto lavorano tutti i processori insieme, negli ultimi due minuti |
| Memoria | Quanta è in uso, negli ultimi due minuti e rispetto a quella disponibile per i programmi |
| Elenco | Ogni applicazione aperta, poi «Scrivania» e «Sistema», in ordine di nome, processore o memoria |
| Ferma… | Chiude subito l'applicazione scelta, dopo una conferma |

- I numeri si aggiornano ogni due secondi. Finché manca la seconda misura compare «…».
- Il 100% di un'applicazione corrisponde a tutti i processori: su un computer con due processori, chi ne occupa uno intero mostra 50%.
- **Sistema** comprende kernel, driver e servizi: tutto ciò che non è un'applicazione né la scrivania.
- La memoria condivisa tra due programmi, come l'immagine di una finestra, conta per chi l'ha creata.

## Fermare un'applicazione

- Prima conviene chiuderla dalla sua finestra: così può chiedere se salvare. RustyMonitor lo ricorda.
- La domanda dice che ciò che non è salvato va perso. Invio da solo sceglie di non fermare nulla.
- La scrivania, il sistema e RustyMonitor stesso non si possono fermare da qui.
- Chi ha fermato un'applicazione non riceve l'avviso che si è interrotta.

## Permessi

RustyMonitor non riceve privilegi. I numeri arrivano dal gestore delle applicazioni, che gli concede tre sole richieste: elenco, uso e arresto delle applicazioni **della sessione in corso**. Non vede i programmi di altri utenti, non conosce i singoli servizi e non può leggere la memoria di nessuno.

Per mostrare i nomi legge le cartelle dei programmi, senza poterle modificare: sono le stesse che vede la scrivania.

## Prove

- **Su Linux:** somme e percentuali, ordine, applicazioni che finiscono durante la domanda, testo al 200%.
- **In QEMU, scenario `monitor`:** due utenti aprono RustyMonitor, uno con il mouse e uno con il tocco. Il primo ferma un'applicazione e la vede sparire. I numeri non si confrontano, perché cambiano a ogni avvio.
- **In QEMU, scenario `servizi`:** il kernel comunica tempo e memoria di un programma solo a chi possiede il suo handle. Il tempo cresce mentre lavora, e la memoria cresce e torna indietro con quella che chiede.

## Limiti attuali

- Non mostra disco, rete, temperatura e scheda grafica: il sistema non li misura ancora.
- Non distingue i singoli servizi né i processi di una stessa applicazione.
- La storia riparte ogni volta che si apre la finestra.
