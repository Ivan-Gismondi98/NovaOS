# Kernel su ARM64

Lo stesso kernel di x86-64 si compila per ARM64 e si avvia nella macchina `virt` di QEMU, con firmware UEFI e Limine. Arriva al primo thread, poi si ferma e lo scrive: **mancano i programmi e i driver**, quindi non c'è ancora un sistema da usare. Nessun computer ARM64 fisico è stato provato. Le scelte sono nelle decisioni [0296](../decisions/0296-kernel-su-arm64.md) e [0297](../decisions/0297-memoria-e-processori-su-arm64.md).

## Che cosa funziona

| Parte | Come | Prova |
|---|---|---|
| Avvio e dati del loader | Limine, stesse richieste e stessi controlli di x86-64 | `arm64-avvio`, `arm64-dati` |
| Messaggi | Porta seriale PL011 e schermo del firmware | `arm64-avvio`, `arm64-dati` |
| Eccezioni | Tabella con 16 ingressi, motivo e registri in ogni messaggio, stack di emergenza se il principale è esaurito | da `arm64-interruzione` a `arm64-stack` |
| Memoria | Tabelle a quattro livelli per le due metà dello spazio; nessuna pagina scrivibile è eseguibile | `arm64-memoria`, da `arm64-liberata` a `arm64-utente-codice` |
| Interrupt e tempo | Controller GICv3, timer e contatore del processore | `arm64-tempo` |
| Processori e thread | Avvio attraverso il firmware (PSCI), messaggi tra processori, scheduler comune | `arm64-processori`, `arm64-thread` |
| Estensioni di virtualizzazione | Se il firmware parte al livello di eccezione 2, come in molti computer reali, il kernel vi resta (VHE); sui processori più vecchi usa il livello 1 | `arm64-virtualizzazione` |
| Spegnimento | Attraverso il firmware (PSCI) | `arm64-spegnimento-diretto` |

`cargo nova run --scenario arm64-avvio` ne esegue uno. I pacchetti necessari e le variabili di ambiente sono in [Build e test](../development/build-e-test.md#scenari-arm64).

## Come è diviso il codice

- `kernel/nova-hal/src/lib.rs` ha un solo elenco di nomi esportati: un'architettura che non li offre tutti non compila.
- `kernel/nova-hal/src/paging.rs` contiene l'algoritmo delle tabelle di pagina, comune. Ogni architettura descrive solo il formato di una voce e come attivare le tabelle. Le prove su Linux usano entrambi i formati.
- `kernel/nova-hal/src/aarch64/` contiene il resto. In `missing.rs` c'è ciò che manca: la risposta è «assente», dove il kernel la prevede, oppure un panic che indica la parte. Niente finge di riuscire.
- Il kernel comune non ha codice per una sola architettura, tranne il punto di ingresso in `entry.rs`.

## Differenze da x86-64

- I processori scartano le traduzioni degli indirizzi con un'istruzione che li raggiunge tutti: non servono messaggi e risposte.
- Il contatore del tempo è nel processore, e la sua frequenza la scrive il firmware. Non si misura.
- La divisione per zero non provoca un'eccezione, quindi non esiste `arm64-divisione`.
- Le protezioni SMEP e SMAP qui si chiamano PXN e PAN. La prima c'è sempre, la seconda sui processori dal 2017 circa.
- Per fermarsi dopo un errore, il kernel invia agli altri processori un interrupt normale: uno che tiene gli interrupt disabilitati senza attendere un blocco si ferma solo quando li riabilita.

## Limiti attuali

- Mancano programmi isolati, chiamate di sistema, difese dall'esecuzione speculativa, driver e i loro interrupt, sospensione.
- La porta seriale e l'orologio della scheda hanno gli indirizzi della macchina `virt`. Altrove il kernel non scrive nulla sulla seriale.
- Il controller degli interrupt deve essere GICv3 o GICv4 e le tabelle ACPI devono esserci: con GICv2, come sul Raspberry Pi 4, o con le sole tabelle Device Tree, il kernel si ferma.
- I core veloci e quelli a basso consumo non si distinguono, e le cache condivise non sono lette dal firmware.
