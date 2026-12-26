# Suoni di sistema

I 40 suoni ufficiali di NOVA OS e le regole con cui saranno riprodotti. I requisiti sono nella REV18, le scelte nella decisione [0059](../decisions/0059-suoni-di-sistema.md).

**Oggi esistono soltanto i file, il catalogo e i loro controlli. Nessun evento riproduce ancora un suono.**

| Percorso | Contenuto |
|---|---|
| `assets/audio/` | I suoni: WAV a 48 kHz, stereo, 16 bit, lo stesso formato del [servizio audio](servizio-audio.md) |
| `assets/audio/catalogo.txt` | Identificatore, file e profilo di ogni evento |
| `assets/audio/SHA256SUMS` | Impronte dei file |
| `docs/audio/suoni/` | Documenti ricevuti con i suoni, invariati |
| `audio/nova-system-sounds` | Lettura del catalogo e controlli |

## Catalogo

```text
rete.persa = system/network/NOVA_Network_Lost.wav standard
```

L'ultima parola è il profilo più ridotto che attiva il suono.

| Profilo | Suoni attivi |
|---|---|
| Silenzioso | Nessuno |
| Minimal | 6, `minimal` |
| Standard, predefinito | 17, `minimal` e `standard` |
| Completo | Tutti i 40 |

## Aggiungere o sostituire un suono

1. Copiare il file in `assets/audio/`, nel formato indicato e lungo al massimo 10 secondi.
2. Aggiornare `catalogo.txt`. L'identificatore di un evento esistente non cambia.
3. Rigenerare le impronte dalla cartella `assets/audio`:

   ```bash
   find . -name '*.wav' -printf '%P\n' | LC_ALL=C sort | xargs sha256sum > SHA256SUMS
   ```

4. Eseguire `cargo nova check`. Un test confronta ancora il catalogo con quello originale: se l'insieme dei suoni cambia, va aggiornato anche il test.

## Prove

Su Linux: catalogo valido ed errato, file mancanti o in più, impronte, formato, stato iniziale uguale al catalogo originale e suoni dell'interfaccia attivi solo in Completo.

## Tappe

| Tappa | Contenuto | Stato |
|---|---|---|
| S1 | File, catalogo e controlli | Realizzata |
| S2 | Regole: profili, preferenze, lettura dei file, limiti alle ripetizioni | Da iniziare |
| S3 | Servizio e interfaccia per i programmi | Da iniziare |
| S4 | Preferenze salvate, anteprima, suoni sostitutivi | Da iniziare |
| S5 | I 7 eventi già presenti nel sistema | Da iniziare |
| S6 | Pagina nelle Impostazioni | Fase 13 |
