#!/usr/bin/env python3
"""Elenca le librerie Rust del motore di NOVA Browser con versione e licenza dichiarata.

Riscrive la tabella in fondo a LICENSES/motore-browser.md; il resto si modifica a mano. Con --check segnala soltanto se
non corrisponde a Cargo.lock.
"""

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUTPUT = ROOT / "LICENSES/motore-browser.md"
TABLE = "| Componente | Versione | Licenza (SPDX) | Fonte |\n|---|---|---|---|\n"


def main():
    command = ["cargo", "metadata", "--format-version", "1", "--locked"]
    folder = ROOT / "browser/nova-engine"
    result = subprocess.run(command, cwd=folder, check=True, capture_output=True)
    everything = json.loads(result.stdout)["packages"]
    # Senza `source` ci sono i nostri componenti e quelli modificati, in third_party.
    packages = [p for p in everything if p["source"] or "/third_party/" in p["manifest_path"]]
    # Chi non dichiara una licenza la indica in un file.
    rows = [
        f"| `{p['name']}` | {p['version']} | {(p['license'] or 'vedere ' + (p['license_file'] or 'NESSUNA')).replace('/', ' OR ')} | {p['repository'] or 'crates.io'} |\n"
        for p in sorted(packages, key=lambda p: (p["name"], p["version"]))
    ]
    old = OUTPUT.read_text(encoding="utf-8")
    text = old.partition(TABLE)[0] + TABLE + "".join(rows)
    if "--check" in sys.argv[1:]:
        if old != text:
            sys.exit(f"{OUTPUT.relative_to(ROOT)} non è aggiornato")
        print("Elenco delle licenze aggiornato.")
        return
    OUTPUT.write_text(text, encoding="utf-8")


if __name__ == "__main__":
    main()
