# 0284 — La shell di NOVA OS dal vivo in RustyTerminal

- **Stato:** Da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Scelta con la delega notturna del responsabile, 29 dicembre 2026: copre anche il via libera che la [0251](0251-shell.md) chiedeva per questa tappa
- **Riferimenti:** decisioni [0159](0159-rustyterminal.md), [0161](0161-terminale.md), [0163](0163-schermo-del-terminale.md) e [0251](0251-shell.md)

## Contesto

brush esegue già script in NOVA OS, ma non si può usare: manca una riga da scrivere, e i programmi scritti con la libreria standard non conoscono il servizio `terminale`. È la seconda tappa della 0251.

## Alternative

**La riga da scrivere**

| Alternativa | Per | Contro |
|---|---|---|
| **Una propria, `terminal/nova-line-editor`** | Circa 500 righe senza chiamate al sistema né dipendenze nuove; la stessa disegna le immagini attese nelle prove | Da mantenere; manca la ricerca nella cronologia |
| `reedline`, che usa brush | Completa, con ricerca e suggerimenti | Si appoggia a `crossterm`, da adattare a NOVA OS e mantenere |
| Quella del terminale | Già pronta | Si corregge solo l'ultimo carattere; nessuna cronologia |

**La tastiera ai programmi avviati**

| Alternativa | Per | Contro |
|---|---|---|
| **Un flusso riempito dalla shell** | Funziona con ogni programma scritto con la libreria standard, senza cambiare l'avvio dei processi | Il programma non sa di essere in un terminale |
| Il servizio `terminale` anche a loro | Come su Linux | Cambia la libreria standard, cioè ogni programma. Resta possibile più avanti |

**I permessi**

| Alternativa | Per | Contro |
|---|---|---|
| **Come un'applicazione qualsiasi** | Le domande già note: leggere e modificare i documenti sono due scelte separate, revocabili nelle Impostazioni | Due domande alla prima apertura |
| Documenti sempre concessi | Nessuna domanda | Un'eccezione proprio per il programma che può cancellare di più |

## Decisione

- RustyTerminal compare tra le applicazioni e si apre con brush. È un'applicazione del sistema: il lanciatore rifiuta la stessa forma a quelle installate.
- La shell vede solo `/documenti`, se concessa e con il permesso concesso, `/dati`, che è sua, `/applicazione` e `/programmi` in sola lettura. Non riceve rete, audio, suoni, segreti né altri servizi, neppure se richiesti.
- I programmi avviati hanno le stesse cartelle e niente di più. Si avviano solo quelli in `/programmi`: un programma copiato tra i documenti è rifiutato.
- Tra i comandi c'è una copia di brush, circa 5 MB, per eseguire uno script con `brush script.sh`.
- Ctrl+C chiude subito il programma in primo piano, e abbandona anche i cicli della shell. I comandi avviati con `&` continuano.
- La cronologia, fino a 1000 righe, resta in `/dati/cronologia`, che le altre applicazioni non vedono. Una riga che comincia con uno spazio non si conserva, come in bash: serve per ciò che non si vuole lasciare scritto.
- `rm` scritto a mano chiede conferma per una cartella o più di tre elementi, come deciso nella 0251.

## Conseguenze

- Un comando sbagliato può eliminare i documenti, senza Cestino. Per questo la modifica è un permesso a parte.
- Restano fuori Ctrl+Z, `fg` e `bg`, Ctrl+R e il completamento degli argomenti dei singoli comandi. L'elenco completo è in [Shell](../apps/shell.md#limiti).
- `CommandExt::writes_to`, nella libreria standard di NOVA OS, dà a un programma il flusso su cui scrivere.
- Tornare indietro significa togliere l'applicazione dall'elenco di quelle del sistema: nessun altro programma ne dipende.

## Verifica

Scenario QEMU `shell-dal-vivo`: due utenti usano RustyTerminal dalla scrivania. Le immagini dello schermo devono coincidere con quelle attese, e i file sul disco si controllano da Linux.
