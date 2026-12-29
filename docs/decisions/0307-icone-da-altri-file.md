# 0307 — Icone prese da un file o da un componente della pagina

- **Stato:** Approvata per delega; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha segnalato il 29 dicembre 2026 che i siti non mostrano tutte le immagini
- **Riferimenti:** specifica, cap. 22; decisioni [0239](0239-memoria-e-resa-di-nova-browser.md) e [0301](0301-resa-dei-siti.md)

## Contesto

Molti siti tengono le icone in un solo file SVG e le richiamano con `<use href="icone.svg#nome">`. La pagina iniziale di ANSA lo fa in 194 punti. Servo capisce solo le icone scritte nella pagina stessa. Non trova nemmeno quelle dentro ai componenti con un albero proprio.

Un terzo difetto faceva sparire le icone già disegnate, per esempio riaprendo ANSA. Servo tiene un solo disegno per tutte le icone uguali, e lo eliminava quando la pagina ne toglieva una.

Due prove su siti veri, nella stessa notte, hanno trovato altre cause:

- **ANSA, dalla seconda apertura:** le immagini aspettavano in coda. Servo chiede a gruppi di 10 i numeri con cui le consegna a chi disegna, e ogni richiesta attende che la pagina sia libera. Con 170 immagini pronte insieme le icone, ultime in coda, comparivano dopo molti secondi.
- **Reddit:** la libreria del sito ripete l'attributo `xmlns`. Per copiare il disegno Servo lo scrive in XML, che non ammette ripetizioni, e lo rifiuta tutto.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove si corregge | In `servo-script`, con la modifica che `cargo nova engine` applica già a una copia | È il punto in cui Servo prepara il disegno |
| Che cosa si copia | Solo il disegno richiesto, con le sfumature e le parti che usa | Un file può contenere centinaia di icone |
| Come | Come testo, nel disegno. Nulla del file entra nella pagina | Un file SVG può contenere programmi: qui non si eseguono |
| Da dove | Solo dallo stesso sito, con le regole di sicurezza che la pagina dichiara | È la regola degli altri browser |
| Limiti | 32 file per pagina, 4 MB ciascuno, 256 KB per disegno | Una pagina non deve consumare la memoria del motore |
| Icone uguali | Il disegno resta finché lo usa almeno un elemento | Disegnarle una per una costerebbe tempo e memoria |
| Immagini in coda | Numeri a gruppi di 256 | Una sola attesa invece di decine. Sono solo contatori, non occupano memoria |
| Ciò che XML rifiuta | Dalla copia si tolgono commenti, `xmlns` ripetuti e nomi come `@click` o `:class` | Non cambiano il disegno, ma lo facevano rifiutare |

## Limiti

- Le regole di stile della pagina che riguardano l'interno di un'icona presa da un file non valgono. Il colore e il riempimento dell'icona sì.
- Un file modificato dopo il caricamento si rilegge solo ricaricando la pagina.

## Alternative

- **Inserire le icone nella pagina** con un programma: più semplice, ma la pagina le vedrebbe cambiare, e molti siti lo vietano.
