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
        [ "$FAKE_QEMU" = nova-muto ] || echo "NOVA OS $FAKE_VERSION: kernel avviato" > "$log"
        printf 'Framebuffer: assente\nACPI: revisione 2\nModuli: 0\n' >> "$log"
        printf 'Tabelle di pagina attive\ndati non eseguibili\nInterrupt attivi\n' >> "$log"
        [ "$FAKE_QEMU" = nova-incompleto ] || echo 'NOVA OS: prova completata' >> "$log"
        # Codice di QEMU quando il kernel segnala una prova riuscita.
        [ "$FAKE_QEMU" = nova-errore ] || exit 33
        exit 0
        ;;
    *) exit 3 ;;
esac
exec sleep 30
