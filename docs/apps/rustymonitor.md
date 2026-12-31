# RustyMonitor

Mostra quanto lavorano il computer e ogni applicazione aperta, e permette di fermarne una che non risponde. Le scelte e i motivi sono nella [decisione 0154](../decisions/0154-rustymonitor.md).

![RustyMonitor in NOVA OS: processore e memoria di ogni applicazione, e la domanda prima di fermarne una](../design/prototipo/nova-os-monitor.jpg)

*Schermate reali in QEMU, affiancate.*

## Uso

| Parte | Che cosa mostra |
|---|---|
| Processore | Quanto lavorano tutti i processori insieme, negli ultimi due minuti |
| Memoria | Quanta è in uso, negli ultimi due minuti e rispetto a quella disponibile per i programmi |
| Memoria per le applicazioni | Normale, scarsa o quasi piena: quanto resta alla sessione, non a tutto il computer |
| Elenco | Ogni applicazione aperta, poi «Scrivania» e «Sistema», in ordine di nome, processore o memoria |
| Consigli | Che cosa conviene fare, se qualcosa non va |
| Ferma… | Chiude subito l'applicazione scelta, dopo una conferma |

- I numeri si aggiornano ogni due secondi. Finché manca la seconda misura compare «…».
- Il 100% di un'applicazione corrisponde a tutti i processori: su un computer con due processori, chi ne occupa uno intero mostra 50%.
- **Sistema** comprende kernel, driver e servizi: tutto ciò che non è un'applicazione né la scrivania.
- La memoria condivisa tra due programmi, come l'immagine di una finestra, conta per chi l'ha creata.

## Fermare un'applicazione

- Prima conviene chiuderla dalla sua finestra: così può chiedere se salvare. RustyMonitor lo ricorda.
- La domanda dice che ciò che non è salvato va perso. Invio da solo sceglie di non fermare nulla.
- La scrivania, il sistema e RustyMonitor stesso non si possono fermare da qui.
- Si fermano anche i programmi che l'applicazione ha avviato, come i comandi di RustyTerminal.
- Chi ha fermato un'applicazione non riceve l'avviso che si è interrotta.

## Consigli

![RustyMonitor in NOVA OS: un'applicazione lavora senza sosta, e il consiglio dice che cosa si può fare](../design/prototipo/nova-os-consigli.jpg)

Compaiono quando la memoria manca, quando un'applicazione o tutto il computer lavorano senza sosta per un minuto, o quando la memoria di un'applicazione cresce senza pause per due. Ognuno dice da quali numeri viene e **non cambia nulla da solo**: «Mostra l'applicazione» la sceglie nell'elenco. Sono regole fisse, senza intelligenza artificiale: i motivi e le soglie sono nella [decisione 0358](../decisions/0358-consigli-con-regole-fisse.md).

## Memoria quasi piena

- **Scarsa** (meno del 15% libero): le applicazioni nascoste liberano ciò che possono preparare di nuovo.
- **Quasi piena** (meno del 7%): lo fanno tutte. Se dopo tre secondi non basta arriva una notifica, che nomina le due applicazioni più grandi e apre RustyMonitor. Non si ripete prima di dieci minuti.
- Nessuna applicazione viene chiusa: decide l'utente. I motivi sono nella [decisione 0289](../decisions/0289-applicazioni-che-liberano-memoria.md).

## Permessi

RustyMonitor non riceve privilegi. I numeri arrivano dal gestore delle applicazioni, che gli concede quattro sole richieste: elenco, uso, memoria rimasta e arresto delle applicazioni **della sessione in corso**. Non vede i programmi di altri utenti, non conosce i singoli servizi e non può leggere la memoria di nessuno.

Per mostrare i nomi legge le cartelle dei programmi, senza poterle modificare: sono le stesse che vede la scrivania.

## Prove

- **Su Linux:** somme e percentuali, ordine, applicazioni che finiscono durante la domanda, testo al 200%.
- **In QEMU, scenario `monitor`:** due utenti aprono RustyMonitor, uno con il mouse e uno con il tocco. Il primo ferma un'applicazione e la vede sparire. I numeri non si confrontano, perché cambiano a ogni avvio.
- **In QEMU, scenario `consigli`:** un comando senza fine nel terminale occupa un processore. Dopo un minuto arriva il consiglio, che porta all'applicazione, e l'utente la ferma.
- **In QEMU, scenario `memoria-piena`:** finestre aperte finché arriva la notifica.
- **In QEMU, scenario `servizi`:** il kernel comunica tempo e memoria di un programma solo a chi possiede il suo handle. Il tempo cresce mentre lavora, e la memoria cresce e torna indietro con quella che chiede.

## Limiti attuali

- Non mostra disco, rete, temperatura e scheda grafica: il sistema non li misura ancora.
- Non distingue i singoli servizi né i processi di una stessa applicazione.
- La storia riparte ogni volta che si apre la finestra.
