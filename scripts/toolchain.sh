# shellcheck shell=bash
# Funzioni comuni a check-prereqs.sh e setup-ubuntu.sh. Non si esegue da solo.

# canale_toolchain <file>: versione di Rust indicata in rust-toolchain.toml.
canale_toolchain() {
    sed -n 's/^[[:space:]]*channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$1" 2>/dev/null
}

# voci_elenco <file> <chiave>: voci di un elenco di rust-toolchain.toml, separate da spazi.
voci_elenco() {
    sed 's/#.*//' "$1" | tr '\n' ' ' \
        | sed -n "s/.*$2[[:space:]]*=[[:space:]]*\[\([^]]*\)\].*/\1/p" | tr -d '"' | tr ',' ' '
}

# toolchain_mancante <file>: stampa ciò che manca (toolchain, componenti o target), una
# voce per riga. Nessun output significa che è tutto installato.
# Non scarica nulla: rustup riceve l'indicazione di non installare da solo.
toolchain_mancante() {
    local canale installati componente target
    canale="$(canale_toolchain "$1")"
    if ! RUSTUP_AUTO_INSTALL=0 rustup toolchain list 2>/dev/null \
        | grep -q "^${canale//./\\.}-"; then
        echo "toolchain Rust $canale"
        return
    fi
    installati="$(RUSTUP_AUTO_INSTALL=0 rustup component list --toolchain "$canale" --installed 2>/dev/null)"
    for componente in $(voci_elenco "$1" components); do
        grep -qE "^${componente}(-x86_64-unknown-linux-gnu)?$" <<<"$installati" \
            || echo "componente Rust $componente"
    done
    installati="$(RUSTUP_AUTO_INSTALL=0 rustup target list --toolchain "$canale" --installed 2>/dev/null)"
    for target in $(voci_elenco "$1" targets); do
        grep -qxF "$target" <<<"$installati" || echo "target Rust $target"
    done
}
