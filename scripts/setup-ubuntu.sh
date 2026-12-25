#!/usr/bin/env bash
# Installa in Ubuntu 24.04 gli strumenti mancanti della Fase 0.
# Mostra prima i comandi esatti e chiede conferma per ogni passaggio.
#
# Uso:    scripts/setup-ubuntu.sh [--dry-run]
#         --dry-run  mostra cosa verrebbe installato, senza modificare nulla
set -euo pipefail

# Versione e impronta ufficiali di rustup-init per x86_64-unknown-linux-gnu.
# Fonte: https://static.rust-lang.org/rustup/archive/<versione>/.../rustup-init.sha256
# Si aggiornano insieme, con una modifica revisionata.
RUSTUP_VERSIONE="1.29.4"
RUSTUP_SHA256="dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13"

simula=0
case "${1:-}" in
    "") ;;
    --dry-run) simula=1 ;;
    *) echo "Uso: $0 [--dry-run]" >&2; exit 2 ;;
esac

radice="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
elenco="$radice/scripts/pacchetti-ubuntu.txt"
cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
export PATH="$cargo_bin:$PATH"
# rustup installa solo dopo la conferma, mai come effetto di un altro comando.
export RUSTUP_AUTO_INSTALL=0
# shellcheck source=scripts/toolchain.sh
. "$radice/scripts/toolchain.sh"

errore() { echo "Errore: $*" >&2; exit 1; }

conferma() {
    local risposta
    if ((simula)); then
        echo "(simulazione: nessuna modifica)"
        return 1
    fi
    read -r -p "$1 [s/N] " risposta || return 1
    [[ $risposta == [sS] ]]
}

# shellcheck source=/dev/null
. /etc/os-release
[[ ${ID:-} == ubuntu && ${VERSION_ID:-} == 24.04 ]] || errore "serve Ubuntu 24.04."
[[ $(uname -m) == x86_64 ]] || errore "serve un sistema x86_64."
((EUID != 0)) || errore "esegui lo script con il tuo utente: sudo viene usato solo per apt."

rinviati=0

echo "== Pacchetti Ubuntu =="
mancanti=()
while IFS='|' read -r pacchetto _; do
    pacchetto="${pacchetto//[[:space:]]/}"
    [[ -z $pacchetto || $pacchetto == \#* ]] && continue
    stato="$(dpkg-query -W -f='${db:Status-Status}' "$pacchetto" 2>/dev/null || true)"
    [[ $stato == installed ]] || mancanti+=("$pacchetto")
done <"$elenco"

if ((${#mancanti[@]} == 0)); then
    echo "Già tutti installati."
else
    echo "Mancano: ${mancanti[*]}"
    echo "Comandi, con privilegi di amministratore dentro Ubuntu:"
    echo "  sudo apt-get update"
    echo "  sudo apt-get install --no-install-recommends ${mancanti[*]}"
    if conferma "Procedo?"; then
        sudo apt-get update
        # Senza -y: apt mostra l'elenco completo e chiede a sua volta conferma.
        sudo apt-get install --no-install-recommends "${mancanti[@]}"
    else
        rinviati=1
    fi
fi

echo
echo "== rustup =="
if [[ -x $cargo_bin/rustup ]]; then
    echo "Già installato: $("$cargo_bin/rustup" --version 2>/dev/null)"
else
    url="https://static.rust-lang.org/rustup/archive/$RUSTUP_VERSIONE/x86_64-unknown-linux-gnu/rustup-init"
    echo "Manca rustup $RUSTUP_VERSIONE. Verrà scaricato da:"
    echo "  $url"
    echo "verificato con SHA-256 e installato solo nella tua home, senza sudo."
    echo "Aggiunge la cartella di Cargo al PATH nei file di avvio della shell."
    if conferma "Procedo?"; then
        command -v curl >/dev/null || errore "manca curl: installa prima i pacchetti Ubuntu."
        temporanea="$(mktemp -d)"
        trap 'rm -rf "$temporanea"' EXIT
        curl --proto '=https' --tlsv1.2 -fsSL "$url" -o "$temporanea/rustup-init"
        echo "$RUSTUP_SHA256  $temporanea/rustup-init" | sha256sum --check --quiet \
            || errore "impronta SHA-256 non corrispondente: installazione interrotta."
        chmod +x "$temporanea/rustup-init"
        "$temporanea/rustup-init" -y --default-toolchain none --profile minimal
    else
        rinviati=1
    fi
fi

echo
echo "== Toolchain del progetto =="
if [[ ! -f $radice/rust-toolchain.toml ]]; then
    echo "rust-toolchain.toml non è ancora nel repository: passaggio rinviato."
    rinviati=1
elif [[ ! -x $cargo_bin/rustup ]]; then
    echo "Serve prima rustup."
    rinviati=1
elif mapfile -t voci_rust < <(toolchain_mancante "$radice/rust-toolchain.toml"); ((${#voci_rust[@]} == 0)); then
    echo "Già installata: Rust $(canale_toolchain "$radice/rust-toolchain.toml")."
else
    echo "Mancano:"
    printf '  %s\n' "${voci_rust[@]}"
    echo "Verrà installata la versione indicata in rust-toolchain.toml:"
    sed -n 's/^[[:space:]]*\(channel\|components\|targets\)/  \1/p' "$radice/rust-toolchain.toml"
    if conferma "Procedo?"; then
        (cd "$radice" && "$cargo_bin/rustup" toolchain install --no-self-update)
    else
        rinviati=1
    fi
fi

echo
if ((rinviati)); then
    echo "Restano passaggi da completare: rilancia lo script quando vuoi."
elif ((simula)); then
    echo "Non manca nulla. Per la verifica: scripts/check-prereqs.sh"
else
    echo "Fatto. Apri un nuovo terminale ed esegui scripts/check-prereqs.sh"
fi
