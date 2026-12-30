# Volumi cifrati

NOVA OS può usare una partizione cifrata nel formato LUKS2, quello di Linux. **Non la crea ancora durante l'installazione, e all'avvio nessuno chiede la frase**: oggi si apre solo nelle prove in QEMU. Le tappe sono nella [decisione 0354](../decisions/0354-disco-cifrato-luks2.md).

```text
driver del disco ── volume cifrato (ha la chiave) ── servizio dei file ── applicazioni
```

| Parte | Compito |
|---|---|
| `storage/nova-encrypted-volume` | Libreria: intestazione, frasi, dati |
| `userland/nova-processor-aes` | AES con le istruzioni del processore |
| `storage/nova-storage`, `encryption.rs` | Il processo che tiene la chiave, vedere la [decisione 0355](../decisions/0355-chiave-del-disco-in-un-processo.md) |
| `storage/nova-volume-manager`, `vault.rs` | Riceve la frase, avvia il processo e lo ferma quando il volume si blocca |

## Com'è fatto un volume

| Posizione | Contenuto |
|---|---|
| 0 | Prima intestazione: 4 KiB fissi e 12 KiB di descrizione in JSON |
| 16 KiB | Seconda intestazione, con lo stesso contenuto |
| 32 KiB | Chiave dei dati, cifrata una volta per ogni frase |
| 16 MiB | Dati |

Una frase non cifra i dati: apre la chiave che li cifra. Si può quindi avere più di una frase, e cambiarne una senza riscrivere il disco.

## Uso della libreria

```rust
let mut header = Header::read(&mut disk)?;
let key = header.unlock(&mut disk, phrase, max_memory)?;
let volume = EncryptedDisk::new(disk, &header, &key)?;
```

`EncryptedDisk` è un `Disk` come gli altri: filesystem e servizi non sanno che sotto i dati sono cifrati. `Header::repair` riscrive l'intestazione rovinata, se l'altra è intera.

## Provarlo con Linux

Con `cryptsetup` installato, `cargo test --release -p nova-encrypted-volume` confronta i due programmi nei due sensi, su file temporanei e senza privilegi. Senza `cryptsetup` quelle prove si saltano, e resta l'impronta di un volume che `cryptsetup` ha già aperto.

`cargo run --release -p nova-encrypted-volume --example velocita` misura quanto costano una frase e la cifratura.

## Velocità

| Dove | Istruzioni | Senza cifratura | Con la cifratura |
|---|---|---:|---:|
| NOVA OS in QEMU, che simula il processore | AES del processore | 57 MB/s | 13 MB/s |
| NOVA OS in QEMU | ordinarie | 49 MB/s | 7 MB/s |
| Libreria, Linux in un contenitore | AES del processore | | da 700 a 1300 MiB/s |
| Libreria, stesso contenitore | ordinarie | | 110 MiB/s |

QEMU simula anche le istruzioni AES, quindi i primi due valori dicono solo che la strada funziona. I servizi di NOVA OS si compilano senza registri vettoriali: per i dati le istruzioni AES sono in `userland/nova-processor-aes`, e senza di esse si usa la libreria di RustCrypto, con lo stesso risultato. Nello stesso contenitore una frase con 256 MiB e tre passaggi richiede circa 0,9 secondi. **Nessuna misura viene da un computer fisico.**

## Che cosa manca

- L'installazione, la schermata per la frase e i dischi esterni cifrati.
- Le istruzioni AES dei processori ARM64.
- Aggiungere, cambiare e togliere una frase.
- La revisione di un esperto: fino ad allora è sperimentale.
