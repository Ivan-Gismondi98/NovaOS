# 0325 — Film consegnati a tratti dai siti

- **Stato:** Approvata; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor, il 29 dicembre 2026: «Sì, YouTube prima di tutto»
- **Riferimenti:** specifica, cap. 22; decisioni [0308](0308-funzioni-mancanti.md) e [0324](0324-audio-e-video.md)

## Contesto

YouTube e molti altri siti non danno al browser l'indirizzo di un file. La pagina scarica tratti di pochi secondi, in qualità diverse, e li consegna con Media Source Extensions. Servo 0.9 non ne ha nulla.

## Decisione

| Argomento | Scelta | Motivo |
|---|---|---|
| Formati | WebM con VP9, Opus e Vorbis; MP4 a frammenti, ma solo con VP9 e Opus | Sono quelli liberi: MP4 è soltanto il contenitore, e Wikimedia lo usa per i video lunghi. H.264, AAC e AV1 si rifiutano prima, e il sito sceglie altro |
| Misure | Fino a 1920x1080 a 30 immagini al secondo, o 1280x720 a 60 | Decodifica solo il processore: dichiarare di più farebbe scegliere al sito un film che va a scatti |
| Lettura dei tratti | Due lettori scritti per questo, `webm.rs` e `mp4.rs` in `browser/nova-media/src` | La libreria per i file vuole un file intero, con un inizio e una fine |
| Memoria | Al massimo 60 MB di immagini e 8 di suono per ogni consegna | Oltre, si toglie ciò che si è visto da più di 10 secondi. Se non basta, la pagina riceve l'errore previsto e attende |
| Cambio di qualità | Dall'immagine chiave del tratto nuovo, senza rivedere né saltare nulla | È ciò che fanno i siti quando la rete migliora o peggiora |
| Salto mentre il film va | Il film continua dal punto nuovo, anche se la pagina chiede di suonare a chi già suona | Servo in quel caso lo fermava: è il blocco trovato con YouTube su GhismoPC il 29 dicembre |
| Fine del film | La decide il lettore, che la dice alla pagina | Servo metteva in pausa il lettore appena il tempo raggiungeva la durata. Se in quel momento attendeva ancora dati, la fine non arrivava mai |
| Fuso orario | Il gestore delle applicazioni legge quello delle Impostazioni e lo dà al browser, che lo passa al motore. Un cambio vale dalla prossima apertura | Senza, le pagine ricevevano l'ora di Greenwich. In NOVA OS YouTube si fermava dopo 20-35 secondi, 7 volte su 7; con il fuso giusto mai, su 3 prove. La ragione sta nel sito e non è nota |
| Collegamento tra pagina e lettore | Un nome casuale di 128 bit, dentro al file che Servo dà al lettore | Servo non va cambiato dove gestisce i video, e una pagina non può indovinare il film di un'altra |
| Dove sta l'interfaccia | In `film.js`, aggiunto a ogni pagina; le funzioni sono in `film.rs` | Come le altre [funzioni mancanti](0308-funzioni-mancanti.md) |

## Limiti

- Niente film protetti (DRM), e quindi niente Netflix e simili.
- Niente consegne da un programma in secondo piano della pagina (worker) né con più contenuti in un solo blocco.
- L'indirizzo del film si riconosce nell'attributo `src` del video e in `srcObject`, non in un elemento `<source>`.
- Un sito può chiedere l'accesso per confermare che non si è un programma automatico. Il browser non lo aggira.
