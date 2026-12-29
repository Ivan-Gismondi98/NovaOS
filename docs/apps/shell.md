# Shell di NOVA OS

[brush](https://github.com/reubeno/brush), scritta in Rust e compatibile con bash, è la shell di NOVA OS. Si usa dal vivo aprendo [RustyTerminal](rustyterminal.md) dalle applicazioni, ed esegue script. Le scelte sono nelle decisioni [0251](../decisions/0251-shell.md), [0284](../decisions/0284-shell-dal-vivo.md) e [0295](../decisions/0295-comandi-per-i-file.md).

```text
brush
brush FILE [ARGOMENTI]
brush -c COMANDI [NOME [ARGOMENTI]]
```

Il programma è `terminal/nova-brush`; le modifiche a brush sono [separate e poche](../../third_party/README.md).

![RustyTerminal in NOVA OS con la shell del sistema: a sinistra file copiati, spostati, eliminati ed elencati, e una pausa fermata con Ctrl+C; a destra, in NOVA Deep Blue, le modifiche rifiutate senza il permesso](../design/prototipo/nova-os-shell.jpg)

*Schermate reali in QEMU, affiancate.*

## Uso dal vivo

| Tasto | Effetto |
|---|---|
| Frecce, Inizio, Fine, Ctrl+A, Ctrl+E | Spostarsi nella riga |
| Ctrl o Alt con le frecce | Spostarsi di una parola |
| Ctrl+W, Ctrl+U, Ctrl+K, Ctrl+Y | Togliere una parola, ciò che precede, ciò che segue; rimettere l'ultimo testo tolto |
| Freccia su e giù | Righe precedenti, anche dei giorni prima |
| Tab | Completare comandi, file e variabili. Una seconda volta mostra le possibilità |
| Ctrl+C | Abbandonare la riga, o fermare ciò che è in esecuzione |
| Ctrl+D su una riga vuota, `exit` | Chiudere |
| Ctrl+L | Pulire lo schermo |

- Una riga incompleta, come `for x in 1 2; do`, va avanti in quella dopo.
- Il testo incollato non si esegue da solo, neppure se ha più righe.
- Un programma avviato riceve ciò che si scrive. Quello che non legge resta per la riga successiva.
- Ctrl+C chiude subito il programma e abbandona il resto della riga, cicli compresi. I comandi avviati con `&` continuano.
- La cronologia conserva 1000 righe, separate per utente. Una riga che comincia con uno spazio non si conserva.
- `rm` scritto a mano chiede conferma per una cartella o più di tre elementi; negli script no.
- `exit` e Ctrl+D chiudono la finestra anche se l'ultimo comando non è riuscito; in bash il suo codice diventerebbe quello della shell. `exit 3` lo mantiene, e la finestra resta aperta per leggerlo.

## Che cosa vede

La prima volta RustyTerminal chiede due permessi separati, che si cambiano nelle Impostazioni.

| Cartella | Contenuto | Accesso |
|---|---|---|
| `/documenti` | I documenti dell'utente. Assente se non concede nulla | Lettura, e scrittura solo con «Modificare i documenti» |
| `/dati` | La cronologia e ciò che la shell scrive per sé | Lettura e scrittura |
| `/programmi` | I comandi che può avviare | Lettura |
| `/applicazione` | brush e il suo manifesto | Lettura |

Non vede i file del sistema, degli altri utenti e delle altre applicazioni, né i dischi esterni. Non riceve rete, audio, notifiche o segreti. Comincia da `/documenti`, oppure da `/dati` se non le sono concessi; si scrive anche `~`.

## Che cosa può fare

- Raggiunge solo le cartelle che riceve da chi la avvia. Non ha rete né altre risorse.
- Avvia soltanto i comandi di NOVA OS, cioè i programmi che si trovano direttamente in `/programmi`. Ricevono le cartelle della shell e nessun permesso in più. Un programma tra i documenti viene rifiutato, con il codice 126.
- Apre un'applicazione installata scrivendone il nome: vedere [sotto](#applicazioni).
- `/dev/null` è dentro la shell: ciò che si scrive scompare e a leggerlo è vuoto. Gli altri programmi non lo vedono come file.

## Applicazioni

![A sinistra il nome «appunti» apre la finestra; a destra «ricette» fa comparire la domanda sulla rete](../design/prototipo/nova-os-applicazioni-dalla-shell.jpg)

*Schermate reali in QEMU, affiancate.*

Il nome di un'applicazione installata la apre, come sceglierla nel dock: `appunti`, `rustyfiles`, `wordcraft`. È il suo identificativo, tutto minuscolo.

- La shell lo chiede al [gestore](gestore-delle-applicazioni.md), che avvisa la scrivania. È la scrivania ad aprirla: fa le stesse domande sui permessi, e se è già aperta ne porta davanti la finestra.
- L'applicazione riceve solo i propri permessi, non quelli della shell, e la sua uscita non compare nel terminale.
- La shell non aspetta che si chiuda. Il codice 0 indica che la scrivania ha ricevuto la richiesta, non che la finestra si è aperta: se manca memoria o si rifiuta una domanda, lo mostra la scrivania.
- Un nome che non esiste dà il codice 127, come un comando assente. Un comando con lo stesso nome ha la precedenza.
- Se l'utente sta rispondendo a una domanda sui permessi, la richiesta è ignorata.
- RustyShot non si apre da qui: vede lo schermo senza chiederlo, perché di solito lo sceglie l'utente, e uno script potrebbe usarlo di nascosto.
- Vale per ciò che si scrive nella shell o si esegue con `source`. Uno script avviato con `brush` e i programmi per Linux non possono aprire applicazioni.

Non si può ancora indicare un documento, come `wordcraft lettera.docx`: l'applicazione si apre, con un avviso. Tab, `type` e `command -v` non conoscono le applicazioni. La scelta è nella decisione [0311](../decisions/0311-applicazioni-dalla-shell.md).

## Comandi

Sono in `terminal/nova-commands`, senza librerie esterne. Le opzioni hanno il significato di quelle di GNU; una che manca è un errore, mai ignorata.

| Comando | Opzioni |
|---|---|
| `ls` | `-a -A -d -F -h -l -p -r -R -S -t -1` |
| `cat` | `-n` |
| `head`, `tail` | `-n -c -q -v` |
| `cp` | `-r -f -i -n -v` |
| `mv` | `-f -i -n -v` |
| `rm` | `-r -R -d -f -i -I -v` |
| `mkdir`, `rmdir` | `-p -v` per il primo |
| `touch` | `-c` |
| `sort` | `-n -r -u` |
| `wc` | `-c -l -m -w` |
| `date` | `-u`, `+FORMATO` |
| `sleep` | Durata in secondi, o con `s`, `m`, `h`, `d` |

- `cp` e `mv` danno al file il suo nome solo quando è completo. Se il computer si spegne a metà resta un file `.rustyfiles-incompleto-N`, che si può eliminare.
- `rm` elimina per sempre, senza Cestino. Rifiuta `/`, le sue cartelle come `/documenti`, `.` e `..`.
- `ls` scrive sempre un nome per riga, e i nomi con spazi senza virgolette. `sort` e `ls` ordinano per codice dei caratteri: le maiuscole vengono prima.
- `date` e `ls -l` usano l'ora UTC.
- `touch` su un file che esiste ne riscrive il primo byte con lo stesso valore: in NOVA OS non c'è ancora un modo di cambiare solo la data.

## Differenze da bash

Dipendono da NOVA OS:

| Che cosa | In NOVA OS |
|---|---|
| Numeri dei processi: `$$`, `$!`, `BASHPID`, `kill` | Assenti. `$$` ferma il comando con un errore, per non dare un numero falso |
| `wait $!` | Attende tutti i comandi avviati con `&` e non ne riporta l'esito |
| File aperti con numeri oltre il 2, come `exec 3<` | Funzionano nella shell, ma i programmi che avvia non li ricevono |
| File dato in ingresso a un programma | Lo legge tutto la shell: se il programma ne usa solo una parte, il resto non torna disponibile |
| `exec programma` | La shell attende la fine del programma e termina con il suo codice |
| Script eseguito con il solo nome, come `./script.sh` | Rifiutato: si scrive `brush script.sh` |

Dipendono da brush 0.6.0, su qualsiasi sistema:

| Che cosa | Risultato |
|---|---|
| Uno script con un errore di sintassi | Non parte affatto; bash esegue le righe precedenti |
| Un errore di sintassi in `eval` | Termina la shell |
| `declare -i n=4+4` | Vale 0. `n=$((4 + 4))` funziona |
| `[[ -v elenco[0] ]]` | Sempre falso per un singolo elemento |
| `trap … RETURN` dentro una funzione | Non viene eseguito |
| `select`, `shopt -s globstar`, `printf '%(%Y)T'` | Assenti |

Una prova controlla l'elenco di brush: se una versione nuova ne corregge uno, lo segnala. I messaggi di errore di brush sono in inglese, quelli dei comandi in italiano.

## Limiti

- Mancano Ctrl+Z, `fg`, `bg` e la ricerca nella cronologia con Ctrl+R.
- Ctrl+C non interrompe `wait`.
- Un programma avviato non sa di essere in un terminale: non può conoscerne la larghezza né leggere un tasto alla volta.
- Chiudendo la finestra finiscono anche i comandi avviati con `&`.

## Prove

Otto script in `terminal/nova-brush/tests/script` provano variabili, calcoli, condizioni, cicli, funzioni, elenchi, file, `/dev/null`, comandi collegati ed errori. Uscita e codice finale devono coincidere con quelli di `bash`; i messaggi di errore no, perché le parole sono diverse.

- `cargo test`, in `terminal/nova-brush`, li confronta su Linux.
- `cargo test --package nova-commands`: ogni comando in una cartella temporanea, confrontato con quello di GNU dove è uguale.
- `cargo test --package nova-line-editor`: correzione, cronologia, righe lunghe e caratteri larghi e 200 sequenze di tasti a caso.
- Lo scenario `shell-dal-vivo` apre RustyTerminal dalla scrivania con due utenti. Controlla ogni immagine dello schermo e, da Linux, i file sul disco: riga corretta, Tab, cronologia anche dopo aver riaperto, un programma che legge la tastiera, Ctrl+C su un programma e su un ciclo, chiusura con conferma, un'applicazione aperta per nome, una assente, RustyShot rifiutata e le domande sui permessi di un'altra. I file creati, copiati, spostati ed eliminati con i comandi si confrontano con quelli attesi. Chi non concede le modifiche non può creare né eliminare file, e un programma fuori da `/programmi` non parte.
- Lo scenario `shell` li esegue in NOVA OS e li confronta con la `bash` del computer che lo avvia. Prova anche il rifiuto di un programma tra i documenti e `hexyl` avviato dalla shell.

Se il processore non ha numeri casuali (`RDRAND`) li fornisce [il kernel](../kernel/processi.md#numeri-casuali).
