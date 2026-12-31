# 0401 — Certificati revocati

- **Stato:** Da rivedere
- **Data:** 31 dicembre 2026
- **Riferimenti:** [connessioni cifrate](0127-connessioni-cifrate.md), [nome del sito nascosto](0360-nome-del-sito-nascosto.md), RFC 5280

## Contesto

Chi ruba la chiave di un sito può mettersi al suo posto finché il certificato non scade. Se il sito se ne accorge, l'autorità che garantiva per lui revoca il certificato: finora NOVA OS non lo sapeva. Vale per i siti, per gli archivi di applicazioni, e per i server dell'ora e dei nomi scelti da un amministratore.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Chiedere all'autorità di ogni sito (OCSP) | Risposta breve | L'autorità sa quali siti si visitano. Alcune, tra cui Let's Encrypt, non rispondono più |
| Elenco unico preparato da altri, come fanno gli altri browser | Nessuna attesa e nessuna domanda durante la navigazione | Serve un server che lo prepari e lo aggiorni ogni giorno: per ora il progetto non ne ha uno |
| **Elenco dell'autorità, letto quando serve** | Nessun server del progetto, e l'elenco è firmato | Una breve attesa alla prima visita |

## Decisione

- **Dopo aver verificato il certificato, e prima di inviare qualsiasi dato, il browser legge l'elenco indicato nel certificato.** Se il certificato c'è, il sito non si apre e non si può continuare lo stesso.
- **Se l'elenco non arriva entro 3 secondi il sito si apre.** Rifiutarlo vorrebbe dire fermare migliaia di siti quando un'autorità ha un guasto. L'elenco continua ad arrivare, e vale per le connessioni successive.
- **La risposta si ricorda per un'ora, solo in memoria.** Se l'elenco non è arrivato si riprova dopo cinque minuti.
- L'elenco viaggia in chiaro. Chi lo altera rovina la firma, e ottiene lo stesso di chi lo blocca.
- L'indirizzo dell'elenco è scritto da altri: come per i siti, non può portare nella rete di casa. Non si seguono altri indirizzi.
- Al massimo quattro elenchi insieme, di 4 MB ciascuno. Le connessioni dei siti passano per questo da 32 a 28.
- **Il server dell'ora e quello dei nomi cifrati si controllano allo stesso modo.** Con l'ora si attendono 10 secondi, prima di fidarsi della risposta. Con i nomi 4, prima di inviare una domanda: l'unica che precede è l'indirizzo dell'elenco, chiesto allo stesso server.
- I due servizi leggono elenchi fino a 512 KB. Uno così occupa circa 3,5 MB, e per questo hanno 2100 pagine di memoria invece di 1000.
- **Gli archivi di applicazioni e gli aggiornamenti si controllano a ogni collegamento**, con gli stessi limiti dell'ora. Ciò che si sa di un certificato vale un'ora, per non chiedere l'elenco per ogni pacchetto. Se l'elenco non arriva resta la firma dell'archivio.
- A leggere l'elenco e a verificarne la firma è `rustls-webpki`, la stessa libreria che verifica i certificati. Di NOVA OS è solo la ricerca dell'indirizzo nel certificato.

## Conseguenze

- **Chi controlla la rete può bloccare l'elenco, e il sito con la chiave rubata si apre.** È il limite di ogni controllo che non ferma la navigazione. Lo toglierebbe solo un elenco già presente nel computer.
- L'autorità vede che qualcuno ha chiesto uno dei suoi elenchi, non quale sito visita. Chi osserva la rete vede lo stesso.
- I certificati senza un indirizzo per l'elenco non si controllano, e nemmeno quelli intermedi.
- Un server dei nomi con la chiave rubata può nascondere anche l'indirizzo dell'elenco: è lo stesso limite di chi blocca la rete.
- Con le autorità vere non è stato provato: le prove usano un'autorità e un elenco di prova.
