#!/bin/sh
# Sostituto di QEMU per i test: FAKE_QEMU sceglie il comportamento da simulare.
for arg in "$@"; do
    case "$arg" in
        file,id=serial0,path=*) log="${arg#file,id=serial0,path=}" ;;
    esac
done

case "$FAKE_QEMU" in
    avvio) echo 'BdsDxe: starting Boot0001' > "$log" ;;
    attesa) echo 'altro testo' > "$log" ;;
    *) exit 3 ;;
esac
exec sleep 30
