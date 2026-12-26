# Suoni di sistema

I 40 suoni ufficiali di NOVA OS e le regole con cui saranno riprodotti. I requisiti sono nella REV18, le scelte nella decisione [0059](../decisions/0059-suoni-di-sistema.md).

**Il servizio esiste e riproduce i suoni che gli vengono chiesti, ma nessun evento reale del sistema lo usa ancora.** Valgono sempre le preferenze predefinite: non si possono ancora cambiare.

| Percorso | Contenuto |
|---|---|
| `assets/audio/` | I suoni: WAV a 48 kHz, stereo, 16 bit, lo stesso formato del [servizio audio](servizio-audio.md) |
| `assets/audio/catalogo.txt` | Identificatore, file e profilo di ogni evento |
| `assets/audio/SHA256SUMS` | Impronte dei file |
| `docs/audio/suoni/` | Documenti ricevuti con i suoni, invariati |
| `audio/nova-system-sounds` | Catalogo, preferenze, lettura dei WAV, limiti alla riproduzione e messaggi |
| `audio/nova-sound-manager` | NOVA Sound Manager, il servizio `suoni` |
| `audio/nova-system-sounds-client` | Accesso dei programmi |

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

## Uso

Un programma segnala un evento con `play` e il suo identificatore, per esempio `rete.persa`. Il servizio risponde appena il suono inizia:

| Risposta | Significato |
|---|---|
| `Played` | Il suono è iniziato |
| `Disabled` | Le preferenze lo escludono |
| `Limited` | Troppi suoni, o lo stesso, in poco tempo |
| `Unavailable` | Manca l'audio, oppure il file non si può leggere |

Un evento che non è nel catalogo viene rifiutato. Il canale arriva alla sessione dell'utente come servizio `suoni`; le applicazioni non lo ricevono. Senza scheda audio il servizio funziona e risponde `Unavailable`. Se il servizio audio riparte, il suono in corso si perde e il successivo usa quello nuovo.

## Preferenze

Ogni utente ha un profilo, un volume e un silenzio generale. Accendere o spegnere un singolo evento crea il profilo Personalizzato a partire da quello in uso, sostituendo il precedente. Scegliere un altro profilo non lo cancella.

```text
nova-suoni 1
profilo personalizzato
volume 80
muto no
base standard
spento file.nel-cestino
```

Un testo errato viene rifiutato per intero. Il salvataggio su disco arriva con la tappa S4.

## Limiti alla riproduzione

- Lo stesso evento non si ripete per 500 ms, né mentre il suo suono è in corso.
- In 2 secondi iniziano al massimo 4 suoni. I 6 di Minimal non hanno questo limite.
- Si sentono al massimo 2 suoni insieme. Uno più importante prende il posto del meno importante; gli altri si perdono, senza coda.

## Aggiungere o sostituire un suono

1. Copiare il file in `assets/audio/`, nel formato indicato e lungo al massimo 10 secondi.
2. Aggiornare `catalogo.txt`. L'identificatore di un evento esistente non cambia.
3. Rigenerare le impronte dalla cartella `assets/audio`:

   ```bash
   find . -name '*.wav' -printf '%P\n' | LC_ALL=C sort | xargs sha256sum > SHA256SUMS
   ```

4. Eseguire `cargo nova check`. Un test confronta ancora il catalogo con quello originale: se l'insieme dei suoni cambia, va aggiornato anche il test.

## Prove

Su Linux: catalogo valido ed errato, file mancanti o in più, impronte, formato, stato iniziale uguale al catalogo originale e suoni dell'interfaccia attivi solo in Completo. Per le regole: profili e modifiche, preferenze salvate e rilette, testi errati, WAV danneggiati, incompleti o in altri formati, 200.000 file alterati a caso, ripetizioni e raffiche.

In QEMU, nel sistema completo:

- scenario `permessi`: un suono esce identico al suo file, campione per campione; lo stesso evento non si ripete finché non è finito, poi sì; un suono spento non parte; eventi inesistenti e nomi errati vengono rifiutati;
- scenario `identita`, senza scheda audio: il servizio parte e risponde.

Non ancora provati: il riavvio del servizio audio durante un suono e l'ascolto su un computer vero.

## Tappe

| Tappa | Contenuto | Stato |
|---|---|---|
| S1 | File, catalogo e controlli | Realizzata |
| S2 | Regole: profili, preferenze, lettura dei file, limiti alle ripetizioni | Realizzata |
| S3 | Servizio e interfaccia per i programmi | Realizzata |
| S4 | Preferenze salvate, anteprima, suoni sostitutivi | Da iniziare |
| S5 | I 7 eventi già presenti nel sistema | Da iniziare |
| S6 | Pagina nelle Impostazioni | Fase 13 |
