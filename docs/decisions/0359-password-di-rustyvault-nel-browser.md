# 0359 — Password di RustyVault in NOVA Browser

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, per delega del responsabile del progetto
- **Riferimenti:** specifica, cap. 22 e 23; decisioni [0086](0086-regole-delle-password.md), [0205](0205-finestra-per-scegliere-un-file.md) e [0230](0230-rustyvault.md)

## Contesto

Una password conservata in RustyVault si usava in una pagina solo passando dagli appunti. La specifica chiede che si proponga nel browser, e soltanto alla stessa origine: protocollo, nome e porta. Il browser è però il programma più esposto: apre pagine di chiunque.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Chi legge l'archivio | Una finestra di sistema, `/programmi/scelta-password`, avviata dal gestore delle applicazioni | Il browser non riceve l'archivio, non sa se esiste né quante voci contiene |
| Che cosa riceve il browser | Il nome utente e la password di una sola voce, dopo un clic | Un browser compromesso ottiene solo ciò che l'utente gli dà |
| Quali voci si vedono | Solo quelle con la stessa origine della pagina. Le altre non si elencano né si cercano | Chi è ingannato da un nome simile non trova la password, e se ne accorge |
| Password principale | Si chiede ogni volta | La finestra non condivide nulla con RustyVault aperto, e nessuno può farla passare in silenzio |
| Come arriva nella pagina | L'utente clicca un campo, poi «Metti il nome» o «Metti la password». Il browser la incolla lì | Nulla si scrive né si invia da solo: una pagina non può raccoglierla con un campo nascosto |
| Per quanto resta nel browser | Un minuto, o finché la pagina non passa a un'altra origine | Dopo un cambio di sito non deve più esserci |
| Chi può chiederla | Solo l'applicazione `nova-browser` che dichiara il motore. Le altre ricevono un rifiuto | Nessun altro programma ha una pagina con un'origine da confrontare |
| Sito non cifrato | Si può usare, con un avviso nella finestra | È la regola della decisione 0086 |

Il sito di una voce si può scrivere anche senza `https://`, o copiando l'indirizzo di una pagina: conta solo l'origine.

## Alternative scartate

- **Il browser legge l'archivio**: un difetto del motore o del browser esporrebbe tutte le password.
- **Riempire i campi da soli all'apertura**: è il modo in cui altri gestori hanno ceduto password a pagine alterate.
- **Riconoscere i campi nella pagina**: richiede di cambiare il motore, e la pagina può mentire su che cosa sono.
- **Un canale con RustyVault aperto**: eviterebbe di riscrivere la password principale, ma RustyVault oggi non parla con nessuno. Si può riconsiderare.

## Conseguenze

- La password principale si riscrive a ogni accesso.
- Un riquadro di un altro sito dentro alla pagina riceve ciò che l'utente vi incolla: il browser confronta solo l'origine della pagina intera.
- Tra il clic e l'arrivo al motore la pagina può cambiare sito da sola: sono pochi millisecondi, gli stessi di un testo incollato a mano.
- Nel motore la password è un testo qualsiasi: la memoria non si azzera.
- Una voce nuova si aggiunge in RustyVault: il browser non propone di conservarla.
- Vale solo per NOVA Browser, non per Brave.

## Verifica

Su Linux: origini simili, protocollo e porta diversi, pagina che cambia sito prima e dopo la scelta, schede, rinuncia, archivio assente, illeggibile o alterato, blocco dopo cinque minuti, messaggi errati. In QEMU, scenario `browser-password`, con il motore vero: `mario` conserva una password in RustyVault, la usa per entrare in un sito cifrato, e su un altro sito non la trova. Il sito riceve proprio quella, e sul disco non si legge.
