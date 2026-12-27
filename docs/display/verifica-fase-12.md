# Fase 12: verifica dei criteri

**Fase conclusa il 26 dicembre 2026**, con i limiti indicati in fondo. Il responsabile del progetto ha approvato l'esame visivo, osservando che c'era ancora poco da provare.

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
| Tempi per immagine e uso del processore | Misurati con KVM su un computer reale | [Tempi](#tempi) |
| Aspetto e uso delle finestre visti da una persona | Approvati | [Esame visivo](#esame-visivo) |
| Limiti dell'hardware documentati | Raggiunto | Sotto, [Schermi](../drivers/schermi.md) e [Finestre](finestre.md#limiti-attuali) |

## Tempi

`cargo nova run --scenario tempi-finestre --kvm` misura quanto il servizio grafico impiega a comporre un'immagine e a consegnarla alla scheda, e la parte del tempo in cui lavora. Servono un computer con KVM e la compilazione ottimizzata, che il comando usa già.

### Su un computer reale

Misura del 26 dicembre 2026 su `main` 72646c1: Intel i7-13700H, WSL con Ubuntu 24.04, QEMU 8.2.2, KVM, due processori virtuali. Quattro esecuzioni riuscite; per ogni riga l'intervallo delle quattro medie e il massimo assoluto.

| Schermo | Azione | Media | Massimo |
|---|---|---:|---:|
| Full HD | Finestra di 960×600 trascinata | 3,2 ms | 11,0 ms |
| Full HD | La stessa finestra ridisegnata per intero | 2,7-4,1 ms | 6,1 ms |
| Full HD | Finestra di 1920×1042 ridisegnata per intero | 3,5-5,8 ms | 10,0 ms |
| 4K | Finestra di 960×600 trascinata | 2,7-3,8 ms | 7,2 ms |
| 4K | La stessa finestra ridisegnata per intero | 2,6-4,3 ms | 7,9 ms |
| 4K | Finestra di 3840×2122 ridisegnata per intero | 11,8-14,4 ms | 20,0 ms |

Il servizio grafico lavora per il 15-41% del tempo, e per il 68-78% nell'ultimo caso. In media ogni azione sta nei 16,7 ms di uno schermo a 60 Hz. A 144 Hz (6,9 ms) ci stanno tutte tranne la finestra a tutto schermo in 4K, e i massimi superano quel tempo in quasi tutti i casi.

I 144 Hz del monitor non sono stati provati: lo schermo virtuale dichiara 75 Hz in Full HD e nessuna frequenza in 4K, dove il servizio usa 60 Hz. Le immagini mostrate sono state circa 71-72 al secondo in Full HD e 57 in 4K.

Misura del 27 dicembre 2026 su `main` 6be5003, stesso computer, tre esecuzioni riuscite. Dal giorno prima il sistema accende la trasparenza da solo, se il computer la regge, e finestre e menu compaiono gradualmente.

| Schermo | Azione | Media | Massimo |
|---|---|---:|---:|
| Full HD | Finestra di 960×600 trascinata | 4,2-4,4 ms | 12,2 ms |
| Full HD | La stessa finestra ridisegnata per intero | 3,3-5,1 ms | 6,8 ms |
| Full HD | Finestra di 1920×1042 ridisegnata per intero | 6,2-6,4 ms | 13,2 ms |
| 4K | Finestra di 960×600 trascinata | 3,7-4,2 ms | 25-29 ms |
| 4K | La stessa finestra ridisegnata per intero | 4,3-4,6 ms | 6,3 ms |
| 4K | Finestra di 3840×2122 ridisegnata per intero | 11,9-12,2 ms | 21,1 ms |

Su quel computer la trasparenza a tutto schermo costa 4,8-5,0 ms per immagine invece di 1,3, sotto il limite di 8,3, quindi è accesa. In emulazione, accenderla allunga le medie di circa un terzo: è la spiegazione più probabile dei valori più alti.

In 4K, mentre si trascina la finestra, in ogni esecuzione almeno un'immagine supera i 16,7 ms. In emulazione non succede e la causa non è ancora accertata: una nuova misura del 27 dicembre su `main` 2c29ac0, sei esecuzioni, esclude la consegna alla scheda, che prende al massimo 1,2 ms, e la quantità di pixel, circa un decimo dello schermo.

Per la prossima misura il servizio grafico dice anche quale immagine è la più lenta e quanto ha richiesto prepararla, cioè stabilire il posto delle finestre e ridisegnare le cornici. Ciò che resta è servito a comporre i pixel.

### Senza KVM

Senza KVM ogni istruzione viene tradotta dall'emulatore. I valori ottenuti così provano solo che la misura funziona:

| Azione | Full HD, media | 4K, media |
|---|---:|---:|
| Finestra di 960×600 trascinata | 19 ms | 19 ms |
| La stessa finestra ridisegnata per intero | 11 ms | 10 ms |
| Finestra a tutto schermo ridisegnata per intero | 30 ms | 120 ms |

A 60 Hz un'immagine dura 16,7 ms, a 144 Hz 6,9. Il ritardo fino al monitor non si può misurare in QEMU: la scheda virtuale conferma solo di aver preso l'immagine.

## Esame visivo

Il 26 dicembre 2026 il responsabile del progetto ha provato le finestre dello scenario `interazione` sul portatile usato per le misure. NOVA OS era in QEMU e lo schermo arrivava attraverso VNC, in una finestra del browser. Gli è stato chiesto se testo, ombre e bordi fossero nitidi e se spostare, ridimensionare e ingrandire le finestre funzionasse come previsto: ha approvato.

L'esame vale per aspetto e comportamento, non per la fluidità.

## Che cosa resta fuori

- La fluidità su un monitor vero: le finestre sono state viste solo attraverso il browser.
- La prova a 144 Hz, che lo schermo virtuale non offre.
- Schede grafiche fisiche: nessuna è supportata. Spettano alla Milestone 10B.
- Dispositivi di input fisici e touchpad.
- Trasparenza delle finestre e scelta del tema: aggiunte con la Fase 13.
