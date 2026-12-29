# 0289 — Applicazioni che liberano memoria quando sta finendo

- **Stato:** Approvata
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor, il 29 dicembre 2026, con il riepilogo del lavoro svolto per sua delega
- **Riferimenti:** REV19, Allegato A, cap. 8; decisioni [0210](0210-memoria-delle-applicazioni.md) e [0288](0288-avviso-di-memoria-quasi-piena.md); [piano della prima tappa](https://claude.ai/artifact/RsbFnHREHN3fhrsejuyULv)

## Contesto

Con la [0288](0288-avviso-di-memoria-quasi-piena.md) il kernel avvisa quando la memoria della sessione sta finendo. Finora il gestore delle applicazioni poteva solo rifiutarne una nuova, anche se quelle aperte tenevano dati che si possono preparare di nuovo: l'immagine già disegnata della finestra, icone, testi disposti, miniature.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Soglie | Scarsa sotto il 15% libero, quasi piena sotto il 7%. Si torna indietro 5 punti più su | Valori del piano. Il margine evita richieste continue a chi oscilla attorno a una soglia |
| Chi decide | Il gestore delle applicazioni | Conosce la memoria di tutta la sessione, e aveva già un canale verso il servizio grafico |
| A chi si chiede | Scarsa: a chi non ha una finestra in vista. Quasi piena: a tutti | Chi si sta usando rallenta per ultimo |
| Prima di rifiutare un'applicazione | Si chiede a tutti, e si attende al massimo 0,3 secondi | Il rifiuto arriva solo se la memoria manca davvero, e chi non risponde non ferma gli altri |
| Come arriva | Un evento del servizio grafico, `MemoryLow` | I programmi leggono già quel canale. Quelli che non lo conoscono, come i programmi per Linux, lo tralasciano |
| Che cosa libera ogni applicazione | `nova-ui` lascia immagine, icone e testi, e li rifà al primo cambiamento. L'applicazione può aggiungere altro con `Application::free_memory` | Vale per tutte senza modificarle. RustyFiles lascia anche le miniature che non si vedono |
| Blocchi da 1 MiB in su | Hanno pagine proprie, per ogni programma di NOVA OS | Prima un'immagine liberata restava al programma, perché attorno c'era altro ancora in uso: la richiesta non dava nulla |
| Che cosa sa l'utente | Se dopo tre secondi la memoria è ancora quasi piena, una notifica nomina le due applicazioni più grandi e apre RustyMonitor. Al massimo una ogni dieci minuti | Prima si prova a rimediare senza disturbare. Con Non disturbare arriva solo nell'elenco |
| RustyMonitor | Una riga dice se la memoria per le applicazioni è normale, scarsa o quasi piena | Il grafico riguarda tutto il computer, che può averne ancora |
| Programmi in esecuzione | Mai chiusi né sospesi | Scelta del piano: nessuno perde il proprio lavoro |

Le anteprime del servizio grafico restano escluse: esistono solo mentre il loro pannello è aperto.

## Alternative

- **Tenere da parte i blocchi grandi appena liberati**, per ridarli a chi ne chiede altri. Meno chiamate al kernel, ma i programmi che non mostrano finestre terrebbero memoria inutile. Da riconsiderare se la misura in 4K lo richiede.
- **Un canale apposito verso ogni applicazione.** Il gestore attende già 63 canali su 64.

## Conseguenze

- La prima modifica a una finestra che ha liberato l'immagine la ridisegna tutta.
- Un programma che chiede e libera di continuo blocchi grandi chiama il kernel ogni volta. Su GhismoPC, il 29 dicembre 2026, i tempi delle finestre in Full HD e in 4K non sono peggiorati rispetto al 27 dicembre.
- Le due immagini condivise con il servizio grafico restano: servono a mostrare la finestra e la sua anteprima.
- Con pochissima memoria la notifica può non riuscire ad aprire RustyMonitor, che come ogni applicazione ne chiede 32 MiB liberi.
- La memoria che un'applicazione non sa di poter liberare resta occupata.

## Verifica

Prove di `nova-app-protocol` sulle soglie, di `nova-window-manager` su chi riceve la richiesta, di `nova-ui` sull'immagine rifatta uguale. In QEMU: `servizi` per i blocchi grandi, `memoria-piena` per tutto il percorso, con le immagini dello schermo confrontate punto per punto.
