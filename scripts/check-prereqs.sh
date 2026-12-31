#!/usr/bin/env bash
# Controlla in sola lettura gli strumenti dentro Ubuntu.
# Non installa e non configura nulla. Le prove usano una cartella temporanea,
# rimossa all'uscita.
#
# Uso:    scripts/check-prereqs.sh
# Uscita: 0 = tutto presente e funzionante, 1 = manca qualcosa, 2 = uso errato.
set -uo pipefail

if (($# > 0)); then
    echo "Uso: $0 (senza argomenti)" >&2
    exit 2
fi

radice="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
elenco="$radice/scripts/pacchetti-ubuntu.txt"
file_toolchain="$radice/rust-toolchain.toml"
# shellcheck source=scripts/toolchain.sh
. "$radice/scripts/toolchain.sh"

# Le shell non di login possono non avere ancora Cargo nel PATH.
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
# Un controllo in sola lettura non deve far scaricare toolchain a rustup.
export RUSTUP_AUTO_INSTALL=0

errori=0
avvisi=0
ok() { printf '[ OK ]     %s\n' "$*"; }
avviso() { printf '[AVVISO]   %s\n' "$*"; avvisi=$((avvisi + 1)); }
manca() { printf '[MANCA]    %s\n' "$*"; errori=$((errori + 1)); }

prove="$(mktemp -d)" || exit 1
trap 'rm -rf "$prove"' EXIT

# Percorso di un comando Linux. WSL aggiunge al PATH i programmi di Windows
# (/mnt/<unità>/...): non contano come installati in Ubuntu.
percorso_linux() {
    local p
    while IFS= read -r p; do
        [[ $p =~ ^/mnt/[a-z]/ ]] || { printf '%s\n' "$p"; return 0; }
    done < <(type -aP "$1" 2>/dev/null)
    return 1
}

# prova <descrizione> <comando...>: esegue una prova reale e ne riporta l'errore.
# Se il comando non c'è, la mancanza è già segnalata tra i pacchetti.
prova() {
    local descrizione=$1 uscita
    shift
    percorso_linux "$1" >/dev/null || { printf '[SALTATA]  %s\n' "$descrizione"; return; }
    if uscita="$("$@" 2>&1)"; then
        ok "$descrizione"
    else
        manca "$descrizione: $(tail -n 1 <<<"$uscita")"
    fi
}

echo "== Sistema =="
# shellcheck source=/dev/null
. /etc/os-release
if [[ ${ID:-} == ubuntu && ${VERSION_ID:-} == 24.04 ]]; then
    ok "$PRETTY_NAME"
else
    manca "Ubuntu 24.04 (trovato: ${PRETTY_NAME:-sconosciuto})"
fi
if [[ $(uname -m) == x86_64 ]]; then
    ok "architettura x86_64"
else
    manca "architettura x86_64 (trovata: $(uname -m))"
fi
kernel="$(uname -r)"
if [[ $kernel == *[Mm]icrosoft* ]]; then
    if [[ $kernel == *WSL2* || -d /run/WSL ]]; then
        ok "WSL2, kernel $kernel"
    else
        manca "WSL2 (il kernel $kernel sembra di WSL1)"
    fi
else
    avviso "ambiente diverso da WSL (kernel $kernel): la guida è pensata per WSL2"
fi
if ((EUID == 0)); then
    avviso "stai usando root: è preferibile un utente normale"
fi
if [[ $radice =~ ^/mnt/[a-z]/ ]]; then
    avviso "il repository è sul disco di Windows: spostalo nella home di Ubuntu"
fi

echo
echo "== Pacchetti Ubuntu =="
while IFS='|' read -r pacchetto verifica scopo; do
    pacchetto="${pacchetto//[[:space:]]/}"
    verifica="${verifica//[[:space:]]/}"
    [[ -z $pacchetto || $pacchetto == \#* ]] && continue
    versione="$(dpkg-query -W -f='${db:Status-Status} ${Version}' "$pacchetto" 2>/dev/null)"
    if [[ $versione != installed\ * ]]; then
        manca "$pacchetto:$scopo"
    elif [[ $verifica == /* && ! -r $verifica ]]; then
        manca "$pacchetto: il file $verifica non è leggibile"
    elif [[ $verifica != /* ]] && ! percorso_linux "$verifica" >/dev/null; then
        manca "$pacchetto: il comando $verifica non è nel PATH"
    else
        ok "$pacchetto ${versione#installed }"
    fi
done <"$elenco"

echo
echo "== Prove di funzionamento =="
printf 'int main(void) { return 0; }\n' >"$prove/prova.c"
printf 'bits 64\nret\n' >"$prove/prova.asm"
prova "cc compila un programma" cc "$prove/prova.c" -o "$prove/prova-c"
prova "gdb si avvia" gdb --batch -nx -ex 'print 1+1'
prova "nasm assembla" nasm -f bin "$prove/prova.asm" -o "$prove/prova.bin"
prova "xorriso crea un'immagine ISO" xorriso -as mkisofs -quiet -o "$prove/prova.iso" "$prove/prova.c"
prova "mtools crea un'immagine FAT" mformat -C -i "$prove/prova.img" -f 1440 ::
prova "QEMU crea una macchina q35" qemu-system-x86_64 -machine q35,accel=tcg \
    -nodefaults -display none -S -monitor none -daemonize -pidfile "$prove/qemu.pid"
[[ -s $prove/qemu.pid ]] && kill "$(<"$prove/qemu.pid")"
if percorso_linux qemu-system-x86_64 >/dev/null; then
    if qemu-system-x86_64 -display help 2>/dev/null | grep -qx gtk; then
        ok "QEMU può aprire una finestra"
    else
        manca "QEMU non può aprire una finestra: serve a cargo nova desktop"
    fi
fi
if [[ -r /dev/kvm && -w /dev/kvm ]]; then
    ok "KVM accessibile (accelerazione facoltativa)"
else
    avviso "KVM non accessibile: QEMU funziona comunque, ma più lentamente (vedi la guida)"
fi

echo
echo "== Rust =="
if ! percorso_linux rustup >/dev/null; then
    manca "rustup"
else
    ok "$(rustup --version 2>/dev/null)"
    canale="$(canale_toolchain "$file_toolchain")"
    mancanti="$(toolchain_mancante "$file_toolchain")"
    if [[ -z $canale ]]; then
        manca "rust-toolchain.toml con la versione di Rust del progetto"
    elif [[ -n $mancanti ]]; then
        while IFS= read -r voce; do manca "$voce"; done <<<"$mancanti"
    else
        ok "$(rustup run "$canale" rustc --version)"
        prova "cargo $canale" rustup run "$canale" cargo --version
        prova "rustfmt" rustup run "$canale" cargo fmt --version
        prova "clippy" rustup run "$canale" cargo clippy --version
        printf 'fn main() {}\n' >"$prove/prova.rs"
        prova "rustc compila un programma" \
            rustup run "$canale" rustc "$prove/prova.rs" -o "$prove/prova-rs"
    fi
fi

echo
if ((errori > 0)); then
    echo "Esito: ambiente incompleto. Mancanze: $errori. Avvisi: $avvisi."
    echo "Per installare ciò che manca: scripts/setup-ubuntu.sh"
    exit 1
fi
echo "Esito: ambiente pronto. Avvisi: $avvisi."
