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
HEADER = """# Librerie del prototipo grafico

Generato da `scripts/design/licenze_prototipo.py`: non modificare a mano.

Servono solo a `graphics/prototype`, che gira su Linux e nelle prove di NOVA OS e non viene distribuito. La licenza è quella dichiarata da ogni pacchetto su crates.io; il testo nei sorgenti va verificato prima di adottare una libreria.

| Componente | Versione | Licenza (SPDX) | Fonte |
|---|---|---|---|
"""


def main():
    command = ["cargo", "metadata", "--format-version", "1", "--locked"]
    result = subprocess.run(command, cwd=ROOT / "graphics", check=True, capture_output=True)
    packages = [p for p in json.loads(result.stdout)["packages"] if p["source"]]
    missing = [p["name"] for p in packages if not p["license"]]
    if missing:
        sys.exit(f"Licenza non dichiarata: {', '.join(missing)}")
    rows = [
        f"| `{p['name']}` | {p['version']} | {p['license'].replace('/', ' OR ')} | {p['repository'] or 'crates.io'} |\n"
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
