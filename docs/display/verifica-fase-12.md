# Fase 12: verifica dei criteri

Stato al 26 dicembre 2026. I requisiti sono quelli della Fase 12 e della Milestone 10 della specifica, per la parte che riguarda schermo, finestre e input. Dock, menu, notifiche, Impostazioni e applicazioni spettano alla Fase 13.

| Requisito | Stato | Dove si verifica |
|---|---|---|
| Disegno sul processore, per avvio e ripristino | Raggiunto | Scenario `grafica`: immagini uguali a quelle di Linux |
| Scheda `virtio-gpu` in QEMU | Raggiunto | Scenario `schermo` |
| NOVA GPU Manager e interfacce dei driver | Iniziale: scelta della scheda e riserva | Scenario `schermo-riserva`; [decisione 0087](../decisions/0087-gpu-manager.md) |
| Librerie di disegno valutate e provate | Raggiunto | [Confronto](../design/NOVA_GRAPHICS_LIBRARIES.md) |
| Servizio grafico, composizione e finestre fuori dal kernel | Raggiunto, in un solo processo | Scenari `finestre` e `interazione` |
| Superfici isolate, permessi per cattura e appunti | Raggiunto | Scenario `riservatezza` |
| Più schermi e ingrandimento | Raggiunto | Scenario `due-schermi` |
| Ripresa dopo un guasto e riserva | Raggiunto | Scenari `riservatezza`, `finestre-firmware` e `schermo-riserva` |
| Tastiera, mouse e tocco | Raggiunto con dispositivi virtuali | Scenari `input` e `interazione` |
| Tempi per immagine e uso del processore | Misura pronta, **valori reali mancanti** | Scenario `tempi-finestre` con `--kvm` |
| Limiti dell'hardware documentati | Raggiunto | Sotto, [Schermi](../drivers/schermi.md) e [Finestre](finestre.md#limiti-attuali) |

## Tempi

`cargo nova run --scenario tempi-finestre --kvm` misura quanto il servizio grafico impiega a comporre un'immagine e a consegnarla alla scheda, e la parte del tempo in cui lavora. Servono un computer con KVM e la compilazione ottimizzata, che il comando usa già.

Senza KVM ogni istruzione viene tradotta dall'emulatore. I valori ottenuti così provano solo che la misura funziona:

| Azione | Full HD, media | 4K, media |
|---|---:|---:|
| Finestra di 960×600 trascinata | 19 ms | 19 ms |
| La stessa finestra ridisegnata per intero | 11 ms | 10 ms |
| Finestra a tutto schermo ridisegnata per intero | 30 ms | 120 ms |

A 60 Hz un'immagine dura 16,7 ms, a 144 Hz 6,9. Il ritardo fino al monitor non si può misurare in QEMU: la scheda virtuale conferma solo di aver preso l'immagine.

## Che cosa manca

- La misura con KVM su un computer reale e l'esame su un monitor vero.
- Schede grafiche fisiche: nessuna è supportata. Spettano alla Milestone 10B.
- Dispositivi di input fisici e touchpad.
- Trasparenza delle finestre e scelta del tema, con le Impostazioni (Fase 13).
