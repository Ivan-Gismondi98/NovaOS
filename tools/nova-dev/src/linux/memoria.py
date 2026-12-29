#!/usr/bin/python3.12
# Più memoria di quella che un programma per Linux riceve senza chiederla.
dati = bytearray(300 << 20)
dati[::4096] = b"x" * (len(dati) // 4096)
print(dati.count(b"x") * 4096 >> 20, "MiB scritti")
