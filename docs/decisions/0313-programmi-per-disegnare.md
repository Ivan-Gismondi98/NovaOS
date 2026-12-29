# 0313 — Conservare i programmi con cui il motore disegna

- **Stato:** Approvata il 29 dicembre 2026 da Il Señor, dopo la prova su GhismoPC
- **Data:** 29 dicembre 2026
- **Riferimenti:** specifica, cap. 22; decisioni [0236](0236-motore-di-nova-browser.md), [0239](0239-memoria-e-resa-di-nova-browser.md) e [0309](0309-conservare-i-cookie.md)

## Contesto

Il 29 dicembre, su un computer vero, le pagine comparivano con lentezza e a scatti. Le librerie grafiche compilano un piccolo programma per ogni modo di disegnare, la prima volta che una pagina lo richiede; intanto la pagina è ferma. Su Linux li conservano su disco. In NOVA OS il motore non ha un disco suo, e li compilava di nuovo a ogni avvio. Togliendo il disco anche a Linux, sullo stesso computer, i tempi diventano gli stessi: l'immagine più lenta passa da 35-49 a 433-444 ms.

## Decisione

1. Appena pronto, il motore disegna una pagina propria, che nessuno vede e che contiene ciò che i siti usano di più. La prima volta il browser aspetta che finisca, al massimo 10 secondi, prima di chiedere quella voluta dall'utente: dopo non potrebbe più conservare nulla. Le volte successive basta che le librerie riconoscano un programma conservato.
2. Le librerie grafiche chiedono i programmi al motore (estensione EGL `EGL_ANDROID_blob_cache`) e non al disco. Il motore li dà al browser, che li conserva e li ridà al motore successivo.
3. **Il browser li accetta solo se quel motore non ha ancora aperto nessuna pagina.** Sono codice che verrà eseguito: un sito che inganna il motore non deve lasciarvi nulla per la volta dopo.
4. Sul disco sono cifrati e autenticati come i [cookie](0309-conservare-i-cookie.md): un file alterato si ignora. Senza i segreti dell'utente non si conservano.

Il motore non riceve permessi, cartelle o servizi in più.

## Conseguenze

- Al primo avvio la preparazione impegna il processore e chi apre subito una pagina la vede qualche secondo dopo, 4 su un computer recente. Succede anche dopo un aggiornamento delle librerie grafiche.
- I programmi dipendono dal processore e dalla versione delle librerie: se cambiano, le librerie non li riconoscono e se ne preparano altri. Il file ha al massimo 8 MiB; oggi occupa circa 600 KB. Quelli che nessuno ha usato nella sessione non si conservano oltre.
- Un modo di disegnare che la pagina di preparazione non contiene si compila ancora quando serve, a ogni avvio.

## Alternative

- **Dare al motore una cartella permanente:** più semplice, ma un sito che lo inganna vi lascerebbe codice.
- **Mettere i programmi già pronti nel pacchetto:** valgono solo per lo stesso tipo di processore.
- **Prepararli a ogni avvio, senza conservarli:** nessun file, ma qualche secondo di lavoro ogni volta e pagine lente per chi ne apre una subito.
