# 0345 — Programmi per Linux su ARM64

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** REV20, Fasi 14B e 18; [Programmi per Linux](../compat/programmi-linux.md#processori-arm64), [decisione 0067](0067-programmi-linux.md), [decisione 0347](0347-programmi-su-arm64.md)

## Contesto

Su x86-64 un programma per Linux si esegue senza modifiche: il kernel rimanda le sue chiamate a un traduttore nello stesso processo. Su ARM64 la chiamata è un'altra istruzione, `svc #0`, i numeri e alcune strutture sono diversi, e il traduttore deve restituire al programma ogni registro com'era. Un programma ARM64 non può farlo da solo, perché ogni salto occupa un registro.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Programmi accettati | **Solo quelli per lo stesso processore** | Eseguire programmi x86-64 su ARM64 richiede di tradurre le istruzioni: è un altro progetto |
| Ritorno al programma | **Un'istruzione del kernel, `svc #0x81`, che legge la posizione dallo stack del programma** | Tutti i registri tornano com'erano |
| | Un registro sacrificato | Un programma interrotto in un punto qualsiasi può averne bisogno |
| Come il traduttore trova la posizione | **Con `GetInterrupted`, che già esiste** | Nessun registro cambia entrando |
| Numeri delle chiamate | **Tradotti all'ingresso in quelli di x86-64** | Il resto del traduttore rimane uno solo |
| Programmi per le prove | **Pacchetti di Ubuntu 24.04 per ARM64, scaricati e controllati con la loro impronta** | Sono programmi veri, mai modificati. Restano fuori dal repository |

## Decisione

Come descritto in [Programmi per Linux](../compat/programmi-linux.md#processori-arm64). Il kernel continua a non conoscere Linux. `svc #0x81` può cambiare solo istruzione, stack e risultati dei confronti del programma che la esegue: il resto dello stato del processore non si legge dalla sua memoria. Se la posizione non si può leggere, il programma termina.

## Conseguenze

- Il kernel ha un'istruzione in più, solo su ARM64 e utile a chiunque. Non dà accesso a nulla che un programma non abbia già.
- Le chiamate che ARM64 non ha, come `open` e `fork`, qui non esistono: i programmi usano `openat` e `clone`.
- Chi compila codice mentre è in esecuzione, come i motori JavaScript, su ARM64 usa istruzioni sulla cache che il kernel vieta. Vanno concesse o simulate prima di provare un browser.
- Per compilare i programmi di prova serve un pacchetto in più, `gcc-aarch64-linux-gnu`. Senza, gli scenari `arm64-linux*` si tralasciano.

## Verifica

Test di `nova-linux-abi`; scenari `arm64-linux`, `arm64-linux-dinamico`, `arm64-linux-thread`, `arm64-linux-segnali`, `arm64-linux-rete`, `arm64-linux-shell`, `arm64-linux-terminale` e `arm64-linux-pacchetti`. `arm64-servizi` prova chiamate ricevute, interruzioni e posizioni errate.
