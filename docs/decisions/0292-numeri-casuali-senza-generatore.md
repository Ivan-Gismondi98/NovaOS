# 0292 — Numeri casuali sui processori senza generatore

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto e, prima della distribuzione, con un esperto di crittografia
- **Data:** 29 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** decisione [0029](0029-identita.md); RFC 8439; NIST SP 800-90B

## Contesto

La decisione 0029 usa i numeri casuali del processore, con l'istruzione `RDRAND`, e rifiuta di creare password se manca. I processori Intel precedenti al 2012 e gli AMD precedenti al 2015 circa non la offrono: su quei computer NOVA OS si avviava, ma non permetteva di creare nemmeno il primo utente.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Origine | Le variazioni di tempo di migliaia di operazioni che leggono la memoria e calcolano, misurate in cicli | Ogni processore a 64 bit ha il contatore dei cicli. È il metodo che anche Linux usa all'avvio, quando non ha ancora altro |
| Controlli | Ogni misura deve differire dalle precedenti, e nessuna può ripetersi troppo spesso, nemmeno a intervalli regolari | Un contatore fermo o troppo regolare si riconosce, e allora si continua a rifiutare |
| Margine | 8192 misure accettate per 256 bit | Ne basta 1/32 di bit ciascuna |
| Numeri | ChaCha20 con una chiave che cambia dopo ogni uso | Algoritmo noto e breve, provato con i valori della RFC |
| Dove | Nel kernel, con la chiamata `Random` (49) | Si raccoglie una volta sola per tutti i programmi |
| Con `RDRAND` | Non cambia nulla | |

## Alternative

- **Continuare a rifiutare.** Escluderebbe i computer più vecchi.
- **Una libreria esterna.** Quelle note per questo metodo sono in C oppure richiedono la libreria standard, che nel kernel non c'è.
- **Un file con un seme salvato al precedente spegnimento.** Utile in aggiunta, ma non risolve il primo avvio.

## Conseguenze

- La prima richiesta dura alcuni millisecondi in più; le altre nulla di percepibile.
- I controlli riconoscono le misure regolari, ma non dimostrano quanto siano imprevedibili su un certo processore. **Il metodo non è stato esaminato da un esperto.**
- La libreria standard di Rust usa la stessa strada.

## Verifica

Prove di `kernel/nova-entropy` su Linux: valori della RFC 8439, contatori fermi, costanti e periodici rifiutati. Lo scenario `portatile-bios` crea il primo utente con un processore senza `RDRAND`.
