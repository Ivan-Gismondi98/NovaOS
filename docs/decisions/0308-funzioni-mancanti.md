# 0308 — Funzioni che i siti si aspettano e Servo non ha

- **Stato:** Approvata per delega; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha chiesto il 29 dicembre 2026 di colmare le lacune del browser scegliendo le opzioni consigliate
- **Riferimenti:** specifica, cap. 22; decisioni [0229](0229-servo-in-nova-os.md) e [0301](0301-resa-dei-siti.md)

## Contesto

Un sito che chiama una funzione inesistente di solito si ferma lì: ciò che viene dopo non compare. Reddit, per esempio, usa `animate` e `getAnimations`, che in Servo 0.9 mancano. Altre funzioni ci sono, ma sono spente o escluse dalla compilazione.

## Decisione

| Funzione | Scelta | Motivo |
|---|---|---|
| Cifratura della pagina (`crypto.subtle`) | Compilata nel motore, con le librerie in Rust di RustCrypto che Servo ha già scelto | Molti accessi e servizi di firma la richiedono |
| `requestIdleCallback`, `animate`, `getAnimations` | Aggiunte da un piccolo programma, `mancanze.js`, prima di quelli della pagina | Servo ha solo un abbozzo di `animate`, senza fine né annullamento: accenderlo sarebbe peggio |
| `document.all` | Aggiunta da `mancanze.js`. Una modifica a Servo la fa risultare `undefined`, come vuole lo [standard](https://html.spec.whatwg.org/multipage/#the-htmlallcollection-interface) | YouTube la confronta con i propri valori: senza, nascondeva i risultati di una ricerca. Un programma della pagina non può creare un oggetto che dice di non esserci |
| Come si muovono | Le animazioni diventano regole CSS, che Servo esegue già | Nessun disegno in più a carico del programma |
| Sfocatura dello sfondo, `OffscreenCanvas`, `execCommand`, `navigator.permissions`, `navigator.storage` | Accese | Provate una per una: funzionano |
| `@container` e colonne di testo | Restano spente | Provate: accenderle non cambia la pagina, e i siti le crederebbero disponibili |

Il programma aggiunge una funzione solo se manca: quando Servo l'avrà, resterà la sua.

## Limiti

- Un'animazione aggiunta così non si somma alle altre (`composite`) e non segue lo scorrimento della pagina. Una regola CSS con `!important` sull'animazione dell'elemento prevale.
- `document.all` si legge per nome, numero e con `item`, ma non si chiama come una funzione: `document.all("nome")` dà errore.
- Una pagina può riconoscere che le funzioni sono aggiunte. Il browser non si presenta come un altro.
- Mancano ancora WebGL e IndexedDB. Per WebAssembly vedere la [decisione 0329](0329-webassembly.md). Per audio e video vedere la [decisione 0324](0324-audio-e-video.md).

## Alternative

- **Completare `animate` dentro Servo:** è la strada giusta, ma richiede di modificare il calcolo degli stili. Conviene farlo con gli autori di Servo, dopo aver mostrato il testo a Il Señor.
- **Lasciare le lacune:** più semplice, ma alcuni siti resterebbero a metà.
