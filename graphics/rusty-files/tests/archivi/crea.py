"""Ricrea gli archivi di prova: python3 crea.py. Servono solo a verificare il codice, non fanno parte del sistema."""

import io
import struct
import zipfile
from pathlib import Path

FOLDER = Path(__file__).parent
DATE = (2026, 12, 27, 6, 0, 0)


def entry(name, method=zipfile.ZIP_DEFLATED, mode=0o100644):
    info = zipfile.ZipInfo(name, DATE)
    info.compress_type = method
    info.create_system = 3
    info.external_attr = mode << 16
    return info


def create(entries):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as archive:
        for info, content in entries:
            archive.writestr(info, content)
    return bytearray(data.getvalue())


def save(name, data):
    (FOLDER / name).write_bytes(data)


def patch(data, signature, offset, value):
    """Cambia un campo in ogni intestazione con questa firma."""
    place = data.find(signature)
    while place >= 0:
        data[place + offset : place + offset + len(value)] = value
        place = data.find(signature, place + 4)
    return data


LOCAL, CENTRAL = b"PK\x03\x04", b"PK\x01\x02"
TEXT = [(entry("nota.txt"), "nota " * 50)]

save("normale.zip", create([
    (entry("cartella/", zipfile.ZIP_STORED, 0o040755), ""),
    (entry("cartella/testo.txt"), "testo " * 200),
    (entry("senza compressione.bin", zipfile.ZIP_STORED), bytes(range(256))),
    (entry("città.txt"), "ciao"),
]))
save("fuori.zip", create([(entry("../fuori.txt"), "x")]))
save("assoluto.zip", create([(entry("/fuori.txt"), "x")]))
save("collegamento.zip", create([(entry("link", mode=0o120777), "/dati")]))
save("file-e-cartella.zip", create([(entry("a"), "x"), (entry("a/b"), "x")]))
save("bzip2.zip", create([(entry("a", zipfile.ZIP_BZIP2), "x" * 99)]))
save("vuoto.zip", create([]))
save("troncato.zip", create(TEXT)[:-30])

twice = create([(entry("nota1.txt"), "x"), (entry("nota2.txt"), "y")])
save("doppio.zip", twice.replace(b"nota2", b"nota1"))
save("somma-errata.zip", patch(patch(create(TEXT), LOCAL, 14, bytes(4)), CENTRAL, 16, bytes(4)))
# Dichiara 10 byte, ma ne contiene 250.
save("troppo-lungo.zip", patch(create(TEXT), CENTRAL, 24, struct.pack("<I", 10)))
save("password.zip", patch(patch(create(TEXT), LOCAL, 6, b"\1\0"), CENTRAL, 8, b"\1\0"))

# Due elementi con gli stessi dati.
overlap = create([(entry("nota1.txt"), "nota " * 500), (entry("nota2.txt"), "")])
first = overlap.find(CENTRAL)
second = overlap.find(CENTRAL, first + 4)
overlap[second + 16 : second + 28] = overlap[first + 16 : first + 28]
overlap[second + 42 : second + 46] = bytes(4)
save("sovrapposti.zip", overlap)

# Numeri di 64 bit anche dove non servono.
data = io.BytesIO()
with zipfile.ZipFile(data, "w") as archive:
    with archive.open(entry("numeri.txt"), "w", force_zip64=True) as target:
        target.write(b"1234567890")
save("grande.zip", data.getvalue())
