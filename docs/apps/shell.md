# Shell di NOVA OS

[brush](https://github.com/reubeno/brush), scritta in Rust e compatibile con bash, è la shell di NOVA OS. Oggi esegue script da file: è la prima delle quattro tappe della [decisione 0251](../decisions/0251-shell.md). Si trova solo sul disco di prova: arriverà nel sistema installato con la seconda tappa, che la porta in RustyTerminal.

```text
brush FILE [ARGOMENTI]
brush -c COMANDI [NOME [ARGOMENTI]]
```

Il programma è `terminal/nova-brush`; le modifiche a brush sono [separate e poche](../../third_party/README.md).

## Che cosa può fare

- Raggiunge solo le cartelle che riceve da chi la avvia. Non ha rete né altre risorse.
- Avvia soltanto i comandi di NOVA OS, cioè i programmi che si trovano direttamente in `/programmi`. Ricevono le cartelle della shell e nessun permesso in più. Un programma tra i documenti viene rifiutato, con il codice 126.
- `/dev/null` è dentro la shell: ciò che si scrive scompare e a leggerlo è vuoto. Gli altri programmi non lo vedono come file.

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

Una prova controlla l'elenco di brush: se una versione nuova ne corregge uno, lo segnala. I messaggi di errore sono in inglese.

## Prove

Otto script in `terminal/nova-brush/tests/script` provano variabili, calcoli, condizioni, cicli, funzioni, elenchi, file, `/dev/null`, comandi collegati ed errori. Uscita e codice finale devono coincidere con quelli di `bash`; i messaggi di errore no, perché le parole sono diverse.

- `cargo test`, in `terminal/nova-brush`, li confronta su Linux.
- Lo scenario `shell` li esegue in NOVA OS e li confronta con la `bash` del computer che lo avvia. Prova anche il rifiuto di un programma tra i documenti e `hexyl` avviato dalla shell.

Se il processore non ha numeri casuali (`RDRAND`) li fornisce [il kernel](../kernel/processi.md#numeri-casuali).
