# 0303 — Preferiti di NOVA Browser

- **Stato:** Approvata per delega; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha chiesto il 29 dicembre 2026 di colmare le lacune del browser
- **Riferimenti:** specifica, cap. 22; decisioni [0237](0237-finestra-di-nova-browser.md) e [0300](0300-schede-e-impostazioni-del-browser.md)

## Contesto

Per tornare su un sito bisognava riscriverne l'indirizzo ogni volta.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Aggiungere e togliere | Una stella accanto all'indirizzo, o Ctrl+D | È il posto in cui la mettono gli altri browser |
| Dove si ritrovano | Nella pagina iniziale, che è anche quella di ogni nuova scheda | Nessuna barra in più sopra alle pagine |
| Dove si conservano | Nel file delle scelte del browser, nella cartella dell'utente | Restano sul computer e gli altri utenti non li vedono |
| Che cosa si conserva | Indirizzo e titolo, senza il nome dell'utente e la password che un indirizzo può contenere | Il file si può leggere |
| Quanti | 100 | L'elenco è uno solo: con di più servono cartelle e ricerca |

Le pagine non sanno di essere tra i preferiti.

## Conseguenze

- Un preferito dice che un sito è stato visitato, e resta dopo la chiusura della finestra. Lo sceglie sempre l'utente.
- Un indirizzo può contenere un codice segreto messo dal sito dopo `?`. Si conserva com'è: toglierlo aprirebbe un'altra pagina.
- Mancano cartelle, ordine a scelta, modifica del nome e importazione da altri browser.
- La cronologia conservata è [un'altra decisione](0352-cronologia-del-browser.md), perché registra tutto senza che lo si chieda.
