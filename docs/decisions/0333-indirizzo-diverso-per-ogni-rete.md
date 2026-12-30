# 0333 — Un indirizzo diverso per ogni rete Wi-Fi

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** proposta durante il lavoro notturno delegato il 30 dicembre 2026
- **Riferimenti:** Fase 10 della roadmap; decisioni [0279](0279-wifi-wpa3.md), [0294](0294-servizio-wifi.md), [0312](0312-reti-wifi-e-password.md) e [0316](0316-driver-realtek-rtl8821ce.md)

## Contesto

Ogni scheda Wi-Fi ha un indirizzo dato dal costruttore, e i messaggi radio lo contengono in chiaro anche quando il resto è cifrato. Chi ascolta in due luoghi, o gestisce due reti, riconosce lo stesso computer. NOVA OS lo trasmetteva sempre, anche solo cercando le reti vicine.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Reti con password | Un indirizzo casuale per ciascuna, sempre lo stesso | Il router ritrova il computer e gli dà lo stesso indirizzo di rete |
| Dove si conserva | Con la password, tra i segreti dell'utente | Chi legge il disco non scopre con quale indirizzo cercare il computer |
| Reti aperte | Un indirizzo nuovo a ogni scelta | Non si conservano, e sono quelle dove è più facile essere seguiti |
| Ricerca | Un indirizzo nuovo ogni volta che si cerca senza essere collegati | Due ricerche non dicono di venire dallo stesso computer |
| Ricerca durante un collegamento | Con l'indirizzo della rete in uso | La scheda ne ha uno solo: cambiandolo perderebbe i messaggi della rete |
| Password sbagliata | L'indirizzo non si conserva. Se la rete era già conservata si riusa il suo | Una rete a cui cambia la password deve ritrovare lo stesso computer |
| Indirizzo della scheda | L'utente può sceglierlo per una singola rete conservata, nelle Impostazioni | Alcune reti ammettono solo i computer in un elenco, dove spesso c'è già quell'indirizzo |
| Ritorno all'altro | Quello riservato alla rete resta conservato | Cambiando idea il router ritrova lo stesso computer |
| Indirizzo IP di prima | Quando cambia quello della scheda Wi-Fi si lascia subito | Usato anche solo per un istante, direbbe che il computer è lo stesso |
| Forma | Casuale, con i due bit che indicano una sola scheda e nessun costruttore | È ciò che prevede la norma, e non può coincidere con una scheda venduta |
| Numeri dei messaggi | Ripartono con il nuovo indirizzo | Continuando dai precedenti direbbero che il computer è lo stesso |
| Chi sceglie | Il servizio Wi-Fi. Il driver riceve solo l'indirizzo da usare | Il driver non sa in quale rete si trova |

Il servizio di rete chiede l'indirizzo a ogni nuovo collegamento. I driver delle schede con il cavo non cambiano: lì chi gestisce la rete vede già a quale presa è collegato il computer.

## Alternative

- **Ricavare l'indirizzo dal nome della rete e da una chiave del computer:** non richiede di conservarlo, ma tornerebbe uguale anche dopo aver dimenticato la rete.
- **Un indirizzo nuovo a ogni collegamento, per tutte le reti:** protegge di più, ma ogni volta il router vedrebbe un computer nuovo, e finirebbe gli indirizzi da assegnare.
- **Tenere quello del costruttore e cambiarlo solo su richiesta:** chi non conosce il problema resterebbe riconoscibile.

## Conseguenze

- Una rete che ammette solo gli indirizzi in un elenco rifiuta il computer finché non vi si aggiunge quello nuovo, che si legge nella pagina Wi-Fi. In alternativa si sceglie lì quello della scheda.
- La scelta è possibile solo dopo che la rete ha accettato la password: una rete nuova con un elenco rifiuta quindi il primo collegamento.
- Le reti per cui si sceglie l'indirizzo della scheda possono riconoscere lo stesso computer, e così chi le ascolta.
- Le reti conservate prima di questa modifica ricevono un indirizzo la prima volta che si usano.
- Due utenti dello stesso computer hanno indirizzi diversi sulla stessa rete.
- L'ultima parte degli indirizzi IPv6 cambia a ogni avvio, ma non passando da una rete all'altra. La vede solo chi gestisce le reti a cui ci si collega, o i siti visitati.
- Resta possibile riconoscere un computer da altri dettagli dei messaggi radio, come fanno alcuni studi.

## Verifica

Vedere [Prove](../network/wifi.md#prove).
