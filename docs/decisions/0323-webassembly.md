# 0323 — WebAssembly nelle pagine, con un interprete

- **Stato:** Approvata; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor, il 29 dicembre 2026: «Sì, con un interprete in Rust»
- **Riferimenti:** specifica, cap. 22; decisioni [0308](0308-funzioni-mancanti.md) e [0322](0322-film-a-tratti.md)

## Contesto

Alcuni siti fanno parte del lavoro con programmi WebAssembly, tra cui i controlli che distinguono le persone dai programmi automatici. Il motore JavaScript di Servo li sa eseguire solo generando codice eseguibile mentre lavora, e in NOVA Browser questo è vietato per sicurezza.

## Decisione

| Argomento | Scelta | Motivo |
|---|---|---|
| Esecuzione | L'interprete [`wasmi`](https://crates.io/crates/wasmi) 2.0.6, in Rust, con licenza MIT o Apache 2.0 | Non genera codice: il motore resta senza memoria scrivibile ed eseguibile |
| Dove sta | `browser/nova-wasm`: l'interfaccia per le pagine in `interfaccia.js`, il collegamento in `lib.rs` | Servo cambia solo in due punti, per aggiungerla a pagine e programmi in secondo piano |
| Memoria di un programma | La pagina la vede direttamente. Quando si sposta o cresce, le viste che la pagina ha già si staccano prima che la pagina riprenda | Una copia sarebbe lenta. Senza il distacco la pagina leggerebbe memoria già liberata |
| Numeri non validi (NaN) | Escono sempre nella stessa forma | Per il motore JavaScript le altre forme sono puntatori: un programma potrebbe costruirne uno |
| Oggetti della pagina | Il programma ne riceve un numero, l'oggetto resta in un elenco del motore JavaScript | Un programma non può inventarne uno, e la pulizia della memoria li conosce |
| Regole della pagina (CSP) | Si rispettano: una pagina che non vuole WebAssembly non lo avvia | È ciò che si aspettano i siti |
| Limiti | 512 MB di memoria e 4 milioni di voci di tabelle per pagina, 50.000 chiamate una dentro l'altra | Oltre, il programma riceve l'errore previsto e la pagina continua |

Le pagine dentro ad altre pagine (iframe) non ricevevano nulla di ciò che il browser aggiunge a Servo, quindi né WebAssembly né le funzioni delle decisioni 0308 e 0322. Ora sì.

## Limiti

- Un interprete è più lento del codice generato dagli altri browser: i giochi e i programmi pesanti vanno a rilento.
- Niente memoria condivisa tra programmi, eccezioni di WebAssembly, memorie oltre i 4 GB.
- Un programma non si può passare da una pagina a un'altra né a un programma in secondo piano: ciascuno compila il proprio.
- Ciò che una pagina avvia resta in memoria finché la pagina è aperta. Un programma senza fine blocca la sua pagina, come succede già con JavaScript.
