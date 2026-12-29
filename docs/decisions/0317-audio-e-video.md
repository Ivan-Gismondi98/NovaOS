# 0317 — Audio e video in NOVA Browser

- **Stato:** Approvata per la prima tappa; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor, il 29 dicembre 2026: «Sì, formati liberi»
- **Riferimenti:** specifica, cap. 22; decisioni [0229](0229-servo-in-nova-os.md) e [0308](0308-funzioni-mancanti.md)

## Contesto

Servo affida audio e video a un componente da scegliere. Quello pronto usa GStreamer, un insieme di librerie in C che conterrebbe anche formati coperti da brevetti. Senza, `<video>` e `<audio>` restano vuoti.

## Decisione

| Argomento | Scelta | Motivo |
|---|---|---|
| Formati | Video VP9; audio Opus, Vorbis, FLAC, MP3 e WAV; file WebM, MP4, Ogg | Si usano senza pagare licenze. H.264 e AAC le richiedono e restano esclusi |
| Librerie | Symphonia per leggere i file, `rusty_vp9` per le immagini, `ruopus` per Opus | Sono scritte in Rust. `ruopus` va compilato con la funzione `spectrograms`: senza, un minuto di suono a sei canali chiede un minuto e un quarto di calcoli invece di mezzo secondo |
| Memoria | Di un film se ne tengono al massimo 24 MB, e Servo non ne conserva una copia | Servo lo teneva intero: più film di seguito esaurivano la memoria. Un sito che non permette di riprendere un file da metà può arrivare a 64 MB |
| Suono con molti canali | Fino a otto, mescolati in due | Così si sente su ogni computer |
| Dove si decodifica | Nel motore isolato | Un file preparato per fare danni trova un processo senza file, rete e dispositivi |
| Chi riproduce il suono | Il browser, che riceve campioni già pronti e li dà al servizio audio | Il motore non raggiunge la scheda audio |
| Che cosa dà il tempo | Il suono uscito davvero. Senza suono, l'orologio | L'orecchio nota una pausa più dell'occhio: le immagini si adeguano. Se il computer è lento il suono continua, e si saltano quelle in ritardo |
| Partenza da sola | Solo per i video senza suono, finché non si fa clic nella pagina o non si preme un tasto | Nessun sito fa rumore senza che lo si chieda |

`browser/nova-media` legge, decodifica e tiene il tempo, e non dipende da Servo.

## Limiti

- **YouTube e molti altri siti non funzionano ancora:** danno il video a pezzi con Media Source Extensions, che è la seconda tappa e vuole un'altra approvazione.
- Un sito che offre solo H.264 o AAC non si vede. La pagina lo sa prima di provare, e può proporre un altro formato.
- Niente sottotitoli, AV1, VP8, video protetti, schermo intero del solo video: il suo pulsante, che in Servo non funziona, è stato tolto.
- La decodifica usa solo il processore. Nel computer delle prove, su Linux, un'immagine 720p richiede in media 4 ms e una 1080p 9.
