# 0142 — Volumi dei suoni di sistema

- **Stato:** Approvata, volumi confermati dopo l'ascolto del 28 dicembre 2026
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto («approvo i volumi»)
- **Riferimenti:** REV18; decisione [0059](0059-suoni-di-sistema.md)

## Contesto

Il volume percepito dei 40 file va da -22,4 a -5,0 LUFS: l'errore copre tutto, l'apertura di un menu si sente appena. I picchi sono quasi tutti a -1,7 dBFS, quindi un suono si può solo abbassare. I file forniti non si modificano.

## Decisione

Ogni suono scende verso il livello del suo gruppo:

| Suoni | Livello, LUFS |
|---|---|
| Avvisi ed errori: `notifiche.avviso`, `notifiche.errore`, `notifiche.fallita`, `dispositivi.non-riconosciuto`, `batteria.scarica`, `batteria.critica`, `file.backup-fallito`, `aggiornamenti.fallito` | -19 |
| Avvio e spegnimento | -20 |
| Altri eventi | -22 |
| Interfaccia | -26 |

- La correzione è in `assets/audio/catalogo.txt`, in decibel interi: resta una differenza di mezzo decibel, che non si nota.
- NOVA Sound Manager la applica mentre riproduce. I file e le loro impronte restano uguali.
- Non si aggiunge mai volume: `batteria.critica`, a -19,2, resta com'è.
- Un file scelto dall'utente esce come l'utente l'ha fatto.
- Il volume scelto dall'utente si applica dopo, come prima.

Il volume percepito è quello momentaneo più alto, su 400 ms, secondo ITU-R BS.1770.

## Alternative scartate

- **Modificare i file.** Sono originali forniti dal responsabile, da conservare.
- **Un volume per ogni gruppo.** Dentro lo stesso gruppo i file differiscono anche di 14 dB.
- **Misurare il volume a ogni riproduzione.** Lavoro ripetuto per un valore che non cambia.

## Verifica

Una prova su Linux misura i 40 suoni con la loro correzione: la differenza dal livello deciso è inferiore a 0,6 dB. Gli scenari con una scheda audio confrontano i campioni usciti con quelli attesi dopo la correzione.
