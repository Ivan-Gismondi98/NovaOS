# 0254 — Le icone del dock crescono al passaggio del puntatore

- **Stato:** Approvata; i dettagli sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor ha chiesto l'effetto il 28 dicembre 2026, prendendo spunto da macOS. Le scelte qui sotto sono di chi lo ha realizzato
- **Riferimenti:** [barra e dock](0102-barra-dock-e-ripartenza.md), [Edit Mode](../design/NOVA_EDIT_MODE.md), [animazioni](../design/NOVA_DESIGN_SYSTEM.md#animazioni)

## Contesto

Il dock indicava l'icona sotto al puntatore con uno sfondo leggero. Si chiede che le icone crescano al passaggio del puntatore e tornino com'erano quando esce, senza perdere fluidità in 4K.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Quanto | L'icona indicata cresce del 70%. Le vicine crescono sempre meno, fino a due posti e mezzo di distanza | La crescita segue il puntatore senza scatti da un'icona all'altra |
| Dock a sinistra | Al massimo il 40% | Il segno delle applicazioni aperte sta tra due icone e deve restare visibile |
| Da dove | In basso le icone poggiano sulla stessa linea ed escono dal dock verso l'alto. Di lato crescono attorno al proprio centro | Non coprono il segno delle applicazioni aperte né ciò che sta sotto |
| Tempo | 200 ms in entrata e in uscita. Se il puntatore rientra a metà strada si riparte dalla dimensione attuale | È la durata prevista per i pannelli; nessun salto |
| Dimensioni del dock | Non cambiano, e le icone restano al centro del proprio posto | Il servizio grafico ridisegna solo le icone, senza ridimensionare la superficie a ogni immagine. In macOS invece il dock si allarga |
| Dove si preme | Tutto il posto dell'icona, dentro al dock | Un'icona ingrandita deve rispondere in ogni punto che resta dentro al dock |
| Bordo del dock | Le icone gli passano davanti, senza essere tagliate | Altrimenti la cima di quella più grande sparirebbe |
| Sfondo dell'icona indicata | Sparisce, resta mentre si preme | Due segni per la stessa cosa |
| Nome | Un poco più in alto finché le icone sono ingrandite | L'icona non lo copre |
| Dita e tastiera | Nessun ingrandimento | Un dito copre l'icona. La tastiera ha già il contorno |
| Movimento ridotto o spento | Nessun ingrandimento, resta lo sfondo di prima | È la scelta dell'utente sulle animazioni |
| Edit Mode | Nessun ingrandimento | Le icone si trascinano, e devono stare ferme |
| Qualità | L'icona si prepara una volta sola alla dimensione massima, poi si rimpicciolisce. A riposo è quella di sempre | Prepararla a ogni immagine costerebbe molto di più; rimpicciolita resta nitida |

## Costo

Misurato su Linux con lo stesso codice, nel contenitore di sviluppo, con uno schermo 3840×2160 al 200% e undici icone:

| Lavoro per ogni immagine | Tempo mediano | Massimo |
|---|---|---|
| La scrivania disegna le icone cambiate | 0,5 ms | 1,2 ms |
| Il servizio grafico le porta sullo schermo, vetro compreso | 0,3 ms | 0,5 ms |

A 60 immagini al secondo il limite è 16,7 ms. Non comprende la consegna alla scheda grafica, e senza macchina virtuale non è ancora misurato.

Su GhismoPC, il 28 dicembre 2026 in 4K, l'ingrandimento richiede al massimo 4,4 ms per immagine. Il Señor lo ha provato lì, in una macchina virtuale, e lo ha confermato.

## Alternative

- **Dock che si allarga come in macOS.** Più vicino all'originale, ma a ogni immagine cambierebbe la superficie, con una memoria nuova.
- **Ingrandimento nel servizio grafico.** Eviterebbe di ridisegnare le icone, ma gli affiderebbe ciò che oggi sa solo la scrivania.
- **Una preferenza per accenderlo e per quanto cresce.** Si può aggiungere. Oggi lo spegne chi riduce le animazioni.

## Riferimenti guardati

Il Señor ha indicato anche Yadokari, WacOS e Windows All-in-One Utility. Le loro pagine pubbliche non descrivono l'ingrandimento, quindi qui non se ne è ripreso nulla. WacOS non ha una licenza libera e Yadokari è a pagamento: codice, icone e suoni non si possono usare.

## Conseguenze

- `nova-ui-core` ha `Node::zoomed` e l'operazione `ScaledIcon`.
- Chi confronta le immagini porta l'effetto alla fine con `State::end_zoom`.
- La parte dell'icona che esce dal dock non risponde: lì il puntatore ha lasciato il dock.

## Verifica

Su Linux, prove di `nova-desktop`: crescita e ritorno, vicine simmetriche, nessuna sovrapposizione né taglio, rientro a metà strada, clic sul bordo, dito, movimento ridotto e spento. In QEMU gli scenari `scrivania` (in basso) e `impostazioni` (a sinistra) confrontano ogni punto dello schermo con le icone ingrandite e, in basso, dopo il ritorno.
