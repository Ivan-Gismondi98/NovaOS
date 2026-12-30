# 0280 — Avvio protetto con Secure Boot, in prova

- **Stato:** Presa per delega, da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** scelte fatte per delega notturna del 29 dicembre 2026
- **Riferimenti:** specifica, cap. 10; decisioni [0003](0003-limine.md), [0065](0065-versioni-del-sistema.md), [0066](0066-installazione-delle-versioni.md) e [0182](0182-caricatore-in-rust.md)

## Contesto

Chi può scrivere sul disco può sostituire il caricatore o il kernel, e il computer li avvia senza accorgersene. Con Secure Boot il firmware avvia solo programmi firmati, ma da solo non basta: kernel e moduli li legge Limine, non il firmware. Ogni passaggio deve quindi controllare il successivo.

La specifica lascia aperta la scelta sul caricatore definitivo e su Secure Boot. **Questa decisione non la anticipa:** riguarda una prova in QEMU, con chiavi di prova, e si può annullare togliendo lo scenario.

## Decisione

```text
firmware ── firma ── nova-boot-selector ── firma, tramite il firmware ── Limine del posto scelto
                                                                           │ impronta scritta nel programma firmato
                                              kernel e moduli ── impronte ── configurazione
```

| Tema | Scelta | Motivo |
|---|---|---|
| Programma di scelta | Firmato. Chiede al firmware di caricare Limine con `LoadImage`, come già faceva | Il firmware controlla anche la seconda firma: nessun controllo nuovo da scrivere |
| Configurazione | La sua impronta BLAKE2B è scritta in Limine con `limine enroll-config`, **prima** della firma | È il modo previsto da Limine. Senza, Limine 12 considera Secure Boot spento |
| Kernel e moduli | Un'impronta BLAKE2B accanto a ogni percorso | Con Secure Boot attivo Limine si ferma se un'impronta manca o non corrisponde |
| Due versioni | Ogni posto ha il proprio Limine firmato, legato ai propri file | Se la firma di uno non va bene, il programma di scelta avvia l'altro |
| Chiavi | Create da ogni esecuzione in una cartella temporanea, poi eliminate. Il firmware virtuale conosce solo quelle | Nessuna chiave privata nel repository. La chiave definitiva è una decisione aperta |
| Strumenti | `sbsigntool` per firmare, `python3-virt-firmware` per le variabili di OVMF, `openssl` e `b2sum`, da Ubuntu 24.04 | Strumenti noti, usati solo per sviluppare: non entrano nel sistema |

`sbsigntool` ha licenza GPL-3.0-or-later con eccezione per OpenSSL, `python3-virt-firmware` GPL-2.0. Lo strumento `limine` si compila dai sorgenti nello stesso archivio di Limine, già controllato con la sua impronta.

Limine resta il caricatore predefinito, nella versione già fissata. Le immagini degli altri scenari e quelle per la chiavetta **non cambiano e non sono firmate**.

## Alternative

- **Un solo file con kernel e moduli, firmato e caricato dal firmware.** Eviterebbe le impronte, ma richiede il [caricatore di NOVA OS](0182-caricatore-in-rust.md), che è ancora in prova e oggi non controlla nulla.
- **Shim, con la firma di Microsoft.** Permetterebbe di avviare NOVA OS senza cambiare le chiavi del computer. Richiede una domanda, una revisione e un certificato: riguarda la distribuzione, non questa prova.

## Che cosa resta scoperto

- **Il volume del sistema.** Servizi e programmi si leggono dopo l'avvio, da un volume che nessuno controlla all'accensione. Chi lo modifica con il computer spento cambia il sistema anche con Secure Boot attivo. Risolto dalla decisione [0331](0331-volume-del-sistema-controllato.md).
- **Lo stato delle versioni non è firmato.** Chi scrive sul disco può scegliere quale delle due versioni firmate parte, anche la più vecchia, ma non farne partire una terza.
- **Una configurazione, un kernel o un modulo alterati fermano Limine**, che non passa all'altra versione. Se la versione era in prova, dopo due riavvii a mano dovrebbe partire quella precedente: con questo disco non è stato provato. Se era già confermata, il computer resta fermo finché non lo si ripara. Un caricatore alterato invece fa partire subito l'altra versione.
- **Versioni pubblicate, installazione e chiavetta** non sono firmate per Secure Boot: serve la chiave definitiva.
- Il sistema in funzione sa se Secure Boot è attivo solo dopo la decisione [0298](0298-stato-di-secure-boot.md).
- Nessuna prova su un computer fisico.

## Verifica

Lo scenario `avvio-protetto` usa OVMF con Secure Boot e lo stesso disco a due versioni di `versione-nuova`. Prima otto avvii da rifiutare:

| Alterazione | Chi rifiuta | Esito |
|---|---|---|
| Programma di scelta senza firma, firmato da altri, o con un byte cambiato | Firmware | Non parte nulla |
| Limine del posto B con un byte cambiato | Firmware | Parte la versione del posto A |
| Configurazione con un byte cambiato | Limine | Si ferma prima del kernel |
| Kernel, o un modulo, con un byte cambiato | Limine | Si ferma prima del kernel |
| Configurazione firmata, ma senza l'impronta del kernel | Limine | Si ferma, e scrive che Secure Boot è attivo |

Poi il disco intatto si avvia fino in fondo, e la nuova versione viene confermata. I messaggi dei rifiuti restano in `target/nova/nova-avvio-protetto.rifiuti.txt`.
