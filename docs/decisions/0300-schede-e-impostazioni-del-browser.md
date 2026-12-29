# 0300 — Schede, impostazioni e notifiche dei siti in NOVA Browser

- **Stato:** Approvata per delega; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha chiesto queste funzioni il 29 dicembre 2026, dopo aver provato il browser
- **Riferimenti:** specifica, cap. 22; decisioni [0237](0237-finestra-di-nova-browser.md), [0238](0238-siti-veri.md) e [0239](0239-memoria-e-resa-di-nova-browser.md)

## Contesto

Il browser aveva una sola scheda, cercava solo con DuckDuckGo, non permetteva di scegliere quali dati eliminare e non mostrava le notifiche dei siti.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Schede | Un solo motore per tutte, al massimo 32. Si disegna solo quella in uso | Un motore occupa almeno 440 MiB: uno per scheda non entra in un computer comune |
| Schede aperte da una pagina | Solo entro 5 secondi da un clic o un tasto | Come negli altri browser, ferma le finestre indesiderate |
| Motore di ricerca | Sette a scelta, DuckDuckGo finché non si cambia. Indirizzi fissi, scritti nel programma | Conferma la scelta della decisione 0238 e nessuna pagina può aggiungerne |
| Dati dei siti | Cookie, dati e copie separati, per tutti o per un sito. Spariscono ancora con la finestra | Eliminare un accesso non deve costare tutti gli altri |
| Notifiche | Chiede il browser, non la pagina. Solo siti cifrati, e solo dopo un clic o un tasto. La risposta si conserva | Il motore non decide nulla: un motore ingannato può al più mostrare avvisi con il nome di un sito già accettato |
| Dove si conservano le scelte | Un file di testo nella cartella dell'applicazione. Se è rovinato valgono le scelte iniziali | Il motore non la vede |

## Conseguenze

- **Le schede non sono isolate tra loro:** chi controllasse il motore le leggerebbe tutte. L'isolamento per sito resta da fare.
- I siti accettati o rifiutati per le notifiche sono la prima traccia dei siti visitati che resta sul disco. Contiene solo quelli a cui si è risposto.
- Servo 0.9 non mostra una notifica senza immagine: il motore ne aggiunge una vuota.
- La modifica a `servo-net` distingue ora la scheda da cui parte ogni connessione, perché i cookie seguono il sito nella sua barra.

## Alternative

- **Un motore per scheda.** Più sicuro, ma con quattro schede servirebbero quasi 2 GiB prima di aprire un sito. Una via intermedia, un motore per sito con un numero massimo, si può valutare in seguito.
- **Conservare i cookie dopo la chiusura.** È comodo, ma cambia ciò che il browser promette oggi: lo decide il responsabile del progetto.
