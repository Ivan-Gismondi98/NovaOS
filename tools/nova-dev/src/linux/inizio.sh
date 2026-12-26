#!/usr/bin/bash
# Prova i programmi di Ubuntu elencati in docs/compat/programmi-provati.md. Si esegue nella cartella personale
# di un'applicazione per Linux: ogni programma deve dare lo stesso risultato che dà su Ubuntu.
set -euo pipefail

errati=0
# prova PROGRAMMA ATTESO COMANDO...: confronta ciò che il comando scrive.
prova() {
    local programma=$1 atteso=$2 ottenuto codice=0
    shift 2
    ottenuto=$("$@" 2>&1) || codice=$?
    if [[ $codice == 0 && $ottenuto == "$atteso" ]]; then
        echo "Provato: $programma"
    else
        echo "ERRATO: $programma, codice $codice: ${ottenuto:0:300}"
        errati=$((errati + 1))
    fi
}

# Come sopra, per più comandi.
sequenza() {
    prova "$1" "$2" bash -euo pipefail -c "$3"
}

mkdir -p lavoro
cd lavoro
seq 1000 > numeri.txt
printf 'mela 3\npera 1\nuva 2\n' > frutta.txt

