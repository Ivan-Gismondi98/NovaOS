#!/usr/bin/env python3
"""Registra come si comporta un terminale di Linux, per le prove di `nova-terminal`.

Ogni riga del risultato è un caso: impostazioni, poi passi. In un passo il terminale riceve dei tasti, mostra qualcosa,
e il programma legge. Uso: scripts/registra-terminale.py > terminal/nova-terminal/tests/linux.txt
"""
import fcntl
import os
import pty
import random
import select
import signal
import struct
import termios

signal.signal(signal.SIGTTOU, signal.SIG_IGN)
KEYS = [3, 28, 127, 21, 4, 0, 1, 0, 17, 19, 26, 0, 18, 15, 23, 22, 0, 0, 0]
INPUT = [0o40, 0o100, 0o200, 0o400, 0o2000, 0o4000, 0o40000]
OUTPUT = [0o1, 0o4, 0o10, 0o20, 0o40, 0o14000]
LOCAL = [0o1, 0o2, 0o10, 0o20, 0o40, 0o100, 0o200, 0o1000, 0o2000, 0o4000, 0o100000]
PIECES = [b"a", b"bc", b"_", b" ", b"  ", b"\t", b"\n", b"\r", "è".encode(), "漢".encode(), b"\x7f", b"\x7f", b"\x17",
          b"\x15", b"\x16", b"\x04", b"\x12", b"\x01", b"\x03", b"\x1c", b"\x08", b"\x1b[A", b";", b"\x80", b"-"]


def drain(file):
    result = b""
    while select.select([file], [], [], 0)[0]:
        result += os.read(file, 65536)
    return result


def options(default, all_options, chance):
    for option in all_options:
        if random.random() < chance:
            default ^= option
    return default


def record(case):
    random.seed(case)
    main, program = pty.openpty()
    os.set_blocking(program, False)
    # Un caso su tre usa impostazioni comuni, gli altri le cambiano a caso.
    chance = 0 if case % 3 == 0 else 0.2
    words = [
        options(0o42400, INPUT, chance), options(0o5, OUTPUT, chance), 0o277, options(0o105073, LOCAL, chance)]
    keys = list(KEYS)
    if case % 5 == 0:
        keys[11] = ord(";")
    if case % 7 == 0:
        keys[6] = 3
    settings = struct.pack("<4IB19B", *words, 0, *keys)
    fcntl.ioctl(program, termios.TCSETS, settings)
    steps = []
    for _ in range(random.randint(1, 4)):
        typed = b"".join(random.choice(PIECES) for _ in range(random.randint(1, 9)))
        written = random.choice([b"", b"", b"$ ", b"x\ty\n", b"\r\n\x08"])
        os.write(program, written)
        os.write(main, typed)
        # L'eco e le righe arrivano da un altro thread del kernel.
        fcntl.ioctl(program, termios.TCGETS, bytearray(64))
        os.sched_yield()
        select.select([], [], [], 0.003)
        if not fcntl.ioctl(program, termios.FIONREAD, bytes(4))[0]:
            select.select([], [], [], 0.01)
        shown = drain(main)
        waiting = struct.unpack("i", fcntl.ioctl(program, termios.FIONREAD, bytes(4)))[0]
        reads = []
        for _ in range(random.randint(0, 3)):
            size = random.choice([1, 2, 4, 100])
            try:
                reads.append(f"{size}={os.read(program, size).hex()}")
            except BlockingIOError:
                reads.append(f"{size}=-")
        if random.random() < 0.15:
            words[3] ^= 0o2
            fcntl.ioctl(program, termios.TCSETS, struct.pack("<4IB19B", *words, 0, *keys))
            reads.append("riga")
        steps.append(f"{written.hex()}:{typed.hex()}:{shown.hex()}:{waiting}:{','.join(reads)}")
    os.close(main)
    os.close(program)
    return " ".join([settings.hex(), *steps])


for case in range(1500):
    # Con il computer occupato l'eco può arrivare tardi: vale ciò che si ripete.
    result = record(case)
    while (again := record(case)) != result:
        result = again
    print(result)
