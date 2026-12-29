# Prototipo su Linux

**Immagini prodotte da codice Rust in esecuzione su Linux, tranne quelle [indicate](#disegnate-da-nova-os).** Le disegna [`graphics/prototype`](../../../graphics/README.md) con `vello_cpu` e `parley`, a 1920×1080 e scala 125%.

| Funziona davvero | Non esiste ancora |
|---|---|
| Lettura e navigazione delle cartelle di Linux, ricerca per nome | Creare, copiare o cancellare file; preferiti |
| Cambio di tema, contrasto elevato, trasparenza automatica o manuale con il suo costo misurato, testo dal 100% al 200% | Salvataggio delle preferenze |
| Focus, frecce, Esc, puntatore, descrizione per le tecnologie assistive | Collegamento a un lettore di schermo |
| Apertura e chiusura di finestre, menu e pannelli | Spostamento e ridimensionamento delle finestre |
| Doppio clic, pressione prolungata, menu contestuale, anteprima, selezione multipla | Associazioni modificabili una per una |
| Edit Mode per dock e Controlli rapidi, profili e regole dei gesti | Widget; salvataggio della disposizione |
| | Scorrimento: gli elementi che non entrano vengono contati |
| | Wi-Fi, Bluetooth, VPN, energia, luminosità, volume: mostrati come "Servizio assente" |

## NOVA Pure

![NOVA Pure](pure-100.jpg)

## NOVA Cosmic

![NOVA Cosmic](cosmic-100.jpg)

## NOVA Deep Blue

![NOVA Deep Blue](deep-blue-100.jpg)

## Disegnate da NOVA OS

Queste tre schermate, a differenza delle altre, sono prodotte da NOVA OS in QEMU e coincidono con quelle di Linux. Sono salvate in un file: NOVA OS non le mostra ancora sullo schermo e non si possono usare.

![Cosmic disegnato da NOVA OS](nova-os-cosmic.jpg)

Nella stessa cartella: `nova-os-pure.jpg` e `nova-os-deep-blue.jpg`. In `nova-os-componenti.jpg` e `nova-os-finestre.jpg` ci sono invece finestre vere, che si usano.

## Con la trasparenza

Nelle Impostazioni si sceglie fra Auto, Accesa e Spenta. Auto decide in base alla velocità misurata. I millisecondi mostrati sono quelli del computer che ha prodotto le immagini.

![Cosmic con la trasparenza](cosmic-trasparenza.jpg)

Nella stessa cartella: `pure-trasparenza.jpg` e `deep-blue-trasparenza.jpg`.

## Clic, gesti ed Edit Mode

Le regole sono quelle del [NOVA Interaction Engine](../NOVA_INTERACTION_ENGINE.md). L'anello mostra l'avanzamento della pressione e il testo che cosa accadrebbe rilasciando.

![Pressione prolungata](pure-pressione.jpg)

![Edit Mode](cosmic-modifica.jpg)

Nella stessa cartella: `deep-blue-menu.jpg` e `pure-anteprima.jpg`. Le immagini si rigenerano con il comando `interazione`.

## Testo al 200%

![Pure, testo al 200%](pure-200.jpg)

Nella stessa cartella: `cosmic-200.jpg` e `deep-blue-200.jpg`.

## Avvio

[`avvio-qemu.png`](avvio-qemu.png) non viene dal prototipo: è lo schermo di QEMU dopo l'avvio del kernel di NOVA OS. Il simbolo sta in `kernel/nova-boot-screen/assets/simbolo.rgb`. Se il logo cambia, si rigenera da `graphics/`:

```bash
cargo run --release -p nova-ui-prototype -- logo-avvio ../kernel/nova-boot-screen/assets/simbolo.rgb
```

Allo stesso modo si rigenerano i caratteri con cui il kernel scrive sullo schermo, da Noto Sans Mono:

```bash
cargo run --release -p nova-ui-prototype -- caratteri-avvio ../kernel/nova-boot-screen/assets/caratteri.bin
```

Una prova in `graphics/` segnala un file non aggiornato.
