#!/usr/bin/env bash
# Crea i certificati del server simulato e le firme di confronto per network/nova-tls, con OpenSSL.
#
# Chiavi e certificati servono solo alle prove: sono pubblici, e nessun programma vero se ne deve fidare.
# I file creati sono nel repository: va ripetuto solo per cambiarli.
set -euo pipefail
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT

key() { # nome, opzioni di genpkey
    openssl genpkey -out "$work/$1.key" "${@:2}" 2>/dev/null
}
# Certificato: file da creare, chiave, nome, chi firma, impronta, inizio, fine, estensioni.
certificate() {
    openssl req -new -key "$work/$2.key" -subj "/CN=$3" -out "$work/request"
    printf '%s\n' "$8" >"$work/extensions"
    local signer=(-cert "$work/$4.crt")
    if [ "$1" = "$4" ]; then
        signer=(-selfsign)
    fi
    openssl ca -batch -notext -config "$work/ca" "${signer[@]}" -keyfile "$work/$4.key" \
        -in "$work/request" -md "$5" -startdate "$6" -enddate "$7" -extfile "$work/extensions" \
        -out "$work/$1.crt" 2>/dev/null
    openssl x509 -in "$work/$1.crt" -outform der -out "$1.der"
}
touch "$work/index"
echo 1000 >"$work/serial"
echo 01 >"$work/number"
cat >"$work/ca" <<END
[ca]
default_ca = prova
[prova]
database = $work/index
serial = $work/serial
new_certs_dir = $work
unique_subject = no
default_md = sha256
crlnumber = $work/number
crl_extensions = elenco
policy = nomi
[nomi]
commonName = supplied
[elenco]
authorityKeyIdentifier = keyid
END

ec() { key "$1" -algorithm EC -pkeyopt "ec_paramgen_curve:$2"; }
rsa() { key "$1" -algorithm RSA -pkeyopt "rsa_keygen_bits:$2"; }

ec radice P-384
ec sconosciuta P-384
rsa intermedia 2048
ec server P-256
key ed25519 -algorithm ED25519
rsa corta 1024

always=(20250101000000Z 20991231000000Z)
authority=$'basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign'
name() { printf 'subjectAltName=DNS:%s' "$1"; }
for root in radice sconosciuta; do
    certificate "$root" "$root" "Autorita di prova $root" "$root" sha384 "${always[@]}" "$authority"
done
certificate intermedia intermedia "Intermedia di prova" radice sha384 "${always[@]}" "$authority"
certificate valido server tls.prova intermedia sha256 "${always[@]}" \
    "$(name tls.prova),DNS:falso.prova,DNS:alterato.prova,DNS:tagliato.prova,DNS:manomesso.prova,IP:10.0.2.2"
certificate siti server siti.prova intermedia sha256 "${always[@]}" \
    "$(name negozio.prova),DNS:banca.prova,DNS:annunci.prova,DNS:vecchio.prova"
certificate scaduto server scaduto.prova intermedia sha256 20250101000000Z 20250201000000Z "$(name scaduto.prova)"
certificate ignoto server ignoto.prova sconosciuta sha384 "${always[@]}" "$(name ignoto.prova)"
# Certificati che dicono dove leggere quali sono stati revocati. Solo il primo lo è.
for name in revocato garantito muto; do
    list=http://elenchi.prova/revocati.crl
    [ "$name" = muto ] && list=http://assente.prova/revocati.crl
    certificate "$name" server "$name.prova" intermedia sha256 "${always[@]}" \
        "$(name "$name.prova")"$'\n'"crlDistributionPoints=URI:$list"
done
openssl ca -batch -config "$work/ca" -cert "$work/intermedia.crt" -keyfile "$work/intermedia.key" \
    -revoke "$work/revocato.crt" 2>/dev/null
openssl ca -batch -config "$work/ca" -cert "$work/intermedia.crt" -keyfile "$work/intermedia.key" -md sha256 \
    -gencrl -crl_lastupdate 20250101000000Z -crl_nextupdate 20991231000000Z -out "$work/revocati.pem" 2>/dev/null
openssl crl -in "$work/revocati.pem" -outform der -out revocati.crl
# Un'autorità intermedia con una chiave troppo corta.
certificate corta corta "Intermedia con chiave corta" radice sha384 "${always[@]}" "$authority"
certificate debole server debole.prova corta sha256 "${always[@]}" "$(name debole.prova)"
# Chi ha un certificato per il proprio nome non può a sua volta garantire per altri.
cp "$work/server.key" "$work/valido.key"
certificate abusivo server abusivo.prova valido sha256 "${always[@]}" "$(name abusivo.prova)"
openssl ec -in "$work/server.key" -outform der 2>/dev/null | tail -c +8 | head -c 32 >server.key

# Firme di confronto: nome, chiave pubblica come nel certificato e firma.
printf 'Messaggio di prova' >"$work/message"
rsa rsa 2048
ec p256 P-256
ec p384 P-384
public() { # Il contenuto della chiave, dopo l'algoritmo.
    openssl pkey -in "$work/$1.key" -pubout -outform der |
        python3 -c '
import sys
data = sys.stdin.buffer.read()
def content(data):
    length, start = data[1], 2
    if length & 128:
        start += length & 127
        length = int.from_bytes(data[2:start], "big")
    return data[start:start + length], data[start + length:]
outer, _ = content(data)
_, rest = content(outer)
bits, _ = content(rest)
print(bits[1:].hex())'
}
hex() { od -An -v -tx1 "$1" | tr -d ' \n'; }
sign() { # nome, chiave, impronta, opzioni
    openssl dgst "-$3" -sign "$work/$2.key" "${@:4}" -out "$work/signature" "$work/message"
    echo "$1 $(public "$2") $(hex "$work/signature")"
}
{
    for digest in 256 384; do
        sign "P256_SHA$digest" p256 "sha$digest"
        sign "P384_SHA$digest" p384 "sha$digest"
    done
    openssl pkeyutl -sign -rawin -inkey "$work/ed25519.key" -in "$work/message" -out "$work/signature"
    echo "ED25519 $(public ed25519) $(hex "$work/signature")"
    for digest in 256 384 512; do
        sign "PKCS1_SHA$digest" rsa "sha$digest"
        sign "PSS_SHA$digest" rsa "sha$digest" -sigopt rsa_padding_mode:pss -sigopt rsa_pss_saltlen:digest
    done
} >../../nova-tls/src/firme.txt
