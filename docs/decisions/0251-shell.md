# 0251 — Shell di NOVA OS

- **Stato:** Piano approvato. Prima tappa realizzata, da rivedere. La seconda è nella [0284](0284-shell-dal-vivo.md), la terza e la quarta nella [0295](0295-comandi-per-i-file.md)
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor, il 28 dicembre 2026, prima per lo studio e poi per il piano, «parti dalla prima tappa»
- **Riferimenti:** decisioni [0022](0022-libreria-standard.md), [0159](0159-rustyterminal.md), [0161](0161-terminale.md) e [0163](0163-schermo-del-terminale.md)

## Contesto

RustyTerminal apre solo le applicazioni per Linux da riga di comando. A NOVA OS manca una propria shell, scritta in Rust come ogni suo programma.

## Alternative

| Alternativa | Per | Contro |
|---|---|---|
| **brush** | Esegue gli script di bash; licenza MIT; nessuna libreria in C; codice per ogni sistema già separato | 159 librerie; la scrittura dal vivo esiste solo per Unix e Windows |
| Nushell | Dati in tabelle, messaggi di errore chiari | Un linguaggio diverso: gli script esistenti non funzionano |
| Una shell propria | Solo ciò che serve | Anni di lavoro per la stessa compatibilità |
| `bash` per Linux, nel traduttore | Già funzionante | In C e per Linux: non sarebbe la shell di NOVA OS |

## Prova eseguita

Fuori dal repository, in QEMU, con brush 0.5.0 (`brush-core` 0.6.0) e circa 20 righe di adattamento:

- funzionano variabili, calcoli, funzioni, cicli, array, espressioni regolari, comandi collegati, lettura e scrittura di file, anche con programmi esterni;
- il programma pesa 4,9 MB, si avvia in circa 0,35 secondi con il processore emulato e riesce con un limite di 8 MiB di memoria;
- mancano `/dev/null`, i numeri dei processi e Ctrl+Z.

Dei comandi di uutils 0.13.0, `sleep`, `wc`, `rm` e `date` si compilano per NOVA OS senza modifiche. `cat`, `ls`, `mkdir`, `head` e `touch` ne richiedono di piccole; `cp`, `mv`, `tail` e `sort` di più grandi.

## Raccomandazione

Quattro tappe, una pull request ciascuna:

1. brush esegue script da file e riconosce `/dev/null`;
2. RustyTerminal si apre da solo con la shell: riga modificabile, cronologia, completamento e Ctrl+C;
3. `ls`, `cat`, `mkdir`, `head`, `touch`, `rm`, `wc`, `date` e `sleep`;
4. `cp`, `mv`, `tail` e `sort`, con la stessa cura di RustyFiles per le copie interrotte.

| Tema | Raccomandazione |
|---|---|
| Che cosa raggiunge | I documenti dell'utente. Nessuna rete né altre risorse |
| Programmi avviati | Solo i comandi di NOVA OS, con le cartelle della shell |
| `rm` scritto a mano | Chiede conferma per una cartella o per più di tre file. Negli script si comporta come in bash |
| Modifiche a brush | Piccole e separate, nel repository. Nulla si invia agli autori senza approvazione |

## Conseguenze

La shell non dà privilegi in più, ma un comando sbagliato può eliminare i documenti. Restano fuori `fg`, `bg`, `kill`, l'avvio di applicazioni installate e i comandi di amministrazione. Finché la shell non è in RustyTerminal, la scelta è del tutto reversibile.

## Verifica

Gli stessi script si eseguono con la `bash` di Ubuntu e in NOVA OS, e i risultati devono coincidere.

## Prima tappa

brush è `terminal/nova-brush`, con un proprio elenco di librerie. Le parti modificate sono in `third_party`. Scelte da rivedere:

- `/dev/null` è un flusso dentro la shell, non un file del sistema: al sistema non si aggiunge nulla;
- `$$` dà un errore invece di un numero inventato, che uno script potrebbe usare per scegliere un nome unico;
- si avviano solo i programmi che si trovano direttamente in `/programmi`;
- i difetti di brush che valgono ovunque non si correggono qui: sono [elencati](../apps/shell.md#differenze-da-bash) e controllati da una prova, così le modifiche restano piccole.
