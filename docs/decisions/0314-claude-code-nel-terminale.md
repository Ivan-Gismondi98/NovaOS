# 0314 — Claude Code nel terminale

- **Stato:** Piano approvato, dettagli da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** il piano, dal responsabile del progetto il 29 dicembre 2026, compresi lo scaricamento da Anthropic sul proprio computer e nessuna copia pubblica
- **Riferimenti:** roadmap, Fase 14B; decisioni [0074](0074-applicazioni-linux.md), [0159](0159-rustyterminal.md) e [0310](0310-programmi-linux-con-vulkan.md)

## Contesto

Il responsabile vuole usare Claude Code in RustyTerminal, al posto dell'applicazione desktop di Claude. È un programma per Linux di 312 MB, con il motore JavaScript Bun, e non è software libero.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Programma | Quello ufficiale, scaricato da npm con versione e impronta fissate nel codice, senza modifiche | La licenza non consente di distribuirne copie o versioni cambiate |
| Pacchetto | Si prepara sul computer di chi lo usa, sempre con la chiave di prova | Così non si può pubblicare per sbaglio |
| Contenuto | Anche `bash`, i comandi di Ubuntu, `git` con HTTPS e le autorità dei certificati | Claude Code lavora avviando comandi, e NOVA OS non ne fornisce ai programmi per Linux |
| Permessi | Rete, documenti e la loro modifica, ognuno con una domanda | Sono i tre che gli servono. Parte dalla cartella Documenti e non vede altro |
| Memoria | 2048 MiB dichiarati | La sola apertura ne usa centinaia |
| Aggiornamenti | Quelli automatici del programma sono spenti | Non può modificare il proprio pacchetto |
| Informazioni su di sé | Alcuni file di `/proc/self`, `/dev/fd` e poco altro, calcolati dal traduttore delle chiamate | Bun e la shell li leggono. Nessuno riguarda altri programmi |

## Alternative

- **Compilarlo per NOVA OS.** Il codice non è disponibile.
- **Installarlo dalla shell del sistema con npm.** La shell non ha la rete, e così resta.
- **Un `/proc` completo, con tutti i processi.** Un programma saprebbe che cosa fanno gli altri.

## Conseguenze

- Ogni versione nuova richiede di cambiare numero e impronta nel codice, e di preparare di nuovo il pacchetto.
- I file messi in memoria si copiano per intero: ogni comando che Claude Code avvia riusando il proprio programma copia circa 230 MB. Funziona, ma l'avvio è lento. Caricare solo le parti usate richiede una nuova funzione del kernel, da decidere a parte.
- Ciò che si scrive, e i file che Claude Code legge per rispondere, vanno ad Anthropic. La domanda sul permesso di rete lo dice.

## Verifica

Scenario `claude-code` in QEMU: il programma si apre in RustyTerminal, chiede se fidarsi della cartella, mostra la schermata principale e riceve un messaggio. Senza un accesso risponde «Not logged in», come su Linux. La prova controlla da sola che la finestra si apra, cambi a ogni passaggio e si chiuda; i testi si guardano nelle schermate. Con un account vero va ancora provato.
