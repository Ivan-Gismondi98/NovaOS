#!/usr/bin/env python3
"""Elenca le librerie del workspace grafico con versione e licenza dichiarata.

Con --check segnala soltanto se l'elenco non corrisponde a Cargo.lock.
"""

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUTPUT = ROOT / "LICENSES/prototipo-grafico.md"
HEADER = """# Librerie della grafica

Generato da `scripts/design/licenze_prototipo.py`: non modificare a mano.

Servono a `graphics/prototype`, che gira su Linux e nelle prove e non viene distribuito. Quelle con "sì" fanno parte anche di `nova-graphics-server`, il servizio grafico di NOVA OS. La licenza è quella dichiarata da ogni pacchetto su crates.io; il testo nei sorgenti va verificato prima di adottare una libreria.

| Componente | Versione | Licenza (SPDX) | Nel servizio grafico | Fonte |
|---|---|---|---|---|
"""


def in_service():
    """Nomi e versioni delle librerie che finiscono nel servizio grafico.

    Le raggiunge tutte da `nova-compositor` e `nova-time-zone`. Cargo conosce il target di NOVA OS solo con la
    libreria standard preparata da `cargo nova`, quindi si usa quello di Linux con le stesse opzioni.
    """
    found = set()
    compositor = ["nova-compositor", "--no-default-features", "--features", "libm"]
    # Il secondo appartiene al workspace principale.
    for folder, package in (("graphics", compositor), (".", ["nova-time-zone"])):
        command = ["cargo", "tree", "--locked", "-p", *package, "-e", "normal"]
        command += ["--target", "x86_64-unknown-linux-gnu", "--prefix", "none", "--format", "{p}"]
        result = subprocess.run(command, cwd=ROOT / folder, check=True, capture_output=True, text=True)
        found.update(tuple(line.split()[:2]) for line in result.stdout.splitlines() if line)
    return found


def main():
    command = ["cargo", "metadata", "--format-version", "1", "--locked"]
    result = subprocess.run(command, cwd=ROOT / "graphics", check=True, capture_output=True)
    packages = [p for p in json.loads(result.stdout)["packages"] if p["source"]]
    missing = [p["name"] for p in packages if not p["license"]]
    if missing:
        sys.exit(f"Licenza non dichiarata: {', '.join(missing)}")
    service = in_service()
    rows = [
        f"| `{p['name']}` | {p['version']} | {p['license'].replace('/', ' OR ')} | {'sì' if (p['name'], 'v' + p['version']) in service else ''} | {p['repository'] or 'crates.io'} |\n"
        for p in sorted(packages, key=lambda p: (p["name"], p["version"]))
    ]
    text = HEADER + "".join(rows)
    if "--check" in sys.argv[1:]:
        if not OUTPUT.exists() or OUTPUT.read_text(encoding="utf-8") != text:
            sys.exit(f"{OUTPUT.relative_to(ROOT)} non è aggiornato")
        print("Elenco delle licenze aggiornato.")
        return
    OUTPUT.write_text(text, encoding="utf-8")


if __name__ == "__main__":
    main()
