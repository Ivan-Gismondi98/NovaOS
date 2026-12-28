# Al secondo avvio l'applicazione può usare il microfono, che registra numeri consecutivi: la parte bassa nel canale
# sinistro, quella alta nel destro.
registra() {
    arecord -q -t raw -f "$1" -r 48000 -c 2 -d 1 "$2"
}
if [[ -e ../suonato ]]; then
    # Il secondo formato lo converte la libreria di ALSA, che usa la memoria condivisa.
    registra S16_LE 2
    registra S24_3LE 3
    prova-linux pulse-microfono
    python3.12 - <<'FINE'
for name, size in ("2", 2), ("3", 3), ("pulse.raw", 2):
    data = open(name, "rb").read()
    # I due byte più significativi di ogni campione.
    parts = [data[index + size - 2] | data[index + size - 1] << 8 for index in range(0, len(data), size)]
    numbers = [low | high << 15 for low, high in zip(parts[::2], parts[1::2])]
    steps = [after - before for before, after in zip(numbers, numbers[1:])]
    # Il microfono simulato è più veloce di uno vero: possono mancare periodi interi, da 240 campioni.
    wrong = [step for step in steps if step < 1 or step % 240 != 1]
    assert len(numbers) == 48000 and not wrong, (name, len(numbers), wrong[:10])
print("Microfono registrato")
FINE
    exit
fi

prova-linux suono
cat nota.raw > /dev/dsp
echo "Nota suonata"
# Senza alcuna configurazione. Il secondo formato non c'è: lo converte la libreria di ALSA.
aplay -q -t raw -f U8 -r 8000 -c 1 nota.raw
aplay -q -t raw -f S24_3LE -r 48000 -c 2 nota24.raw
# Con il protocollo di PulseAudio, e con il microfono negato.
prova-linux pulse
prova aplay "**** List of PLAYBACK Hardware Devices ****
card 0: NOVA [NOVA OS], device 0: NOVA OS [NOVA OS]
  Subdevices: 1/1
  Subdevice #0: NOVA OS" aplay -l
if errore=$(registra S16_LE negato 2>&1); then
    echo "ERRATO: microfono concesso"
    errati=$((errati + 1))
elif [[ $errore != *"Permission denied"* ]]; then
    echo "ERRATO: $errore"
    errati=$((errati + 1))
fi
touch ../suonato
