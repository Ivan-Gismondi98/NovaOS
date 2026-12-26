# Sfondi

Tre sfondi originali, uno per tema. **Adottati per delega il 26 dicembre 2026, da rivedere con Il Señor.**

| File | Tema | Soggetto |
|---|---|---|
| `pure.jpg` | NOVA Pure | Montagne innevate alla luce radente, bosco e lago |
| `cosmic.jpg` | NOVA Cosmic | Nebulosa viola, pianeta, città e lago |
| `deep-blue.jpg` | NOVA Deep Blue | Montagna notturna, pianeta, città e lago |

![NOVA Pure](pure.jpg)

![NOVA Cosmic](cosmic.jpg)

![NOVA Deep Blue](deep-blue.jpg)

## Origine

| Voce | Valore |
|---|---|
| Autore | Progetto NOVA OS, con codice scritto da Claude |
| Strumento | `nova-wallpaper`, in Rust con la sola libreria standard |
| Licenza | Quella del progetto, ancora da scegliere (A-01) |
| Materiale di terzi | Nessuno |

I riferimenti hanno ispirato composizione e luce; nessun loro pixel è stato usato. Il programma costruisce un terreno con rumore ed erosione simulata, lo illumina e ne calcola il riflesso nel lago. Cielo, stelle, nebulosa, pianeta e città sono funzioni matematiche.

## Rigenerare

Da `graphics/`:

```sh
cargo run --release -p nova-wallpaper -- tutti <cartella> 3840 2 3
```

Gli argomenti facoltativi sono larghezza, campioni per lato del pixel e thread. Il comando scrive PNG in formato 16:9. A 3840×2160 servono alcuni minuti per tema; per una prova bastano `960 1`.

I JPEG del repository misurano 2560×1440 e derivano dai PNG 3840×2160, ridotti e compressi con Pillow. I PNG non sono archiviati per le dimensioni.

Il seme è fisso: sulla stessa macchina gli stessi argomenti danno sempre la stessa immagine, qualunque sia il numero di thread. Fra piattaforme diverse sono possibili differenze minime nei calcoli in virgola mobile.

## Limiti

- Sono immagini di sintesi, non fotografie: da vicino rocce, alberi e città restano semplificati.
- Esiste solo il formato 16:9. Per schermi ultralarghi o verticali serve un'inquadratura dedicata.
- Il contrasto dietro al vetro è stato misurato su tutta la superficie di queste immagini: nel punto peggiore testi e collegamenti restano oltre 5:1 e i bordi dei controlli ad almeno 3,7:1. Uno sfondo scelto dall'utente può essere più sfavorevole.

## Versioni provvisorie

`pure-provvisorio.svg`, `cosmic-provvisorio.svg` e `deep-blue-provvisorio.svg` sono i disegni usati nei primi mockup, generati da `scripts/design/genera_sfondi.py`. Restano come documentazione di quelle prove.
