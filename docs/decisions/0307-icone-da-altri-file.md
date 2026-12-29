# 0307 — Icone prese da un file o da un componente della pagina

- **Stato:** Approvata per delega; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha segnalato il 29 dicembre 2026 che i siti non mostrano tutte le immagini
- **Riferimenti:** specifica, cap. 22; decisioni [0239](0239-memoria-e-resa-di-nova-browser.md) e [0301](0301-resa-dei-siti.md)

## Contesto

Molti siti tengono le icone in un solo file SVG e le richiamano con `<use href="icone.svg#nome">`. La pagina iniziale di ANSA lo fa in 194 punti. Servo capisce solo le icone scritte nella pagina stessa. Non trova nemmeno quelle dentro ai componenti con un albero proprio.

Un terzo difetto faceva sparire le icone già disegnate, per esempio riaprendo ANSA. Servo tiene un solo disegno per tutte le icone uguali, e lo eliminava quando la pagina ne toglieva una.

Due prove su siti veri, nella stessa notte, hanno trovato altre cause:

- **ANSA, dalla seconda apertura:** le foto, già nella copia sul computer, arrivano tutte insieme. Servo le consegnava alla pagina una dopo l'altra, con i programmi che ciascuna fa partire, e ridisegnava solo dopo l'ultima. Le icone erano in fondo alla coda. Intanto la pagina restava incompleta per secondi.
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
| Molte immagini insieme | La pagina si ridisegna anche tra una e l'altra, al massimo ogni decimo di secondo e per un quarto del tempo. Le icone passano davanti alle foto | La norma del web lo permette tra due lavori qualsiasi. Vale anche per clic e scorrimento |
| Consegna delle immagini | A gruppi di 256 invece di 10 | Ogni gruppo aspettava che la pagina fosse libera |
| Ciò che XML rifiuta | Dalla copia si tolgono commenti, `xmlns` ripetuti e nomi come `@click` o `:class` | Non cambiano il disegno, ma lo facevano rifiutare |

## Limiti

- Le regole di stile della pagina che riguardano l'interno di un'icona presa da un file non valgono. Il colore e il riempimento dell'icona sì.
- Un file modificato dopo il caricamento si rilegge solo ricaricando la pagina.

## Alternative

- **Inserire le icone nella pagina** con un programma: più semplice, ma la pagina le vedrebbe cambiare, e molti siti lo vietano.
