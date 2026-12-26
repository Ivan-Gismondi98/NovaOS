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
    nova|nova-incompleto|nova-errore|nova-muto)
        [ "$FAKE_QEMU" = nova-muto ] || echo "NOVA OS $FAKE_VERSION" > "$log"
        [ "$FAKE_QEMU" = nova-incompleto ] || echo 'NOVA OS: prova di avvio completata' >> "$log"
        [ "$FAKE_QEMU" = nova-errore ] && exit 1
        exit 0
        ;;
    *) exit 3 ;;
esac
exec sleep 30
