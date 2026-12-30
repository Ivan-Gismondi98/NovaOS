# Volumi cifrati

`storage/nova-encrypted-volume` legge e scrive volumi LUKS2, il formato dei dischi cifrati di Linux. **È una libreria: NOVA OS non cifra ancora il disco.** Le tappe e i motivi sono nella [decisione 0354](../decisions/0354-disco-cifrato-luks2.md).

## Com'è fatto un volume

| Posizione | Contenuto |
|---|---|
| 0 | Prima intestazione: 4 KiB fissi e 12 KiB di descrizione in JSON |
| 16 KiB | Seconda intestazione, con lo stesso contenuto |
| 32 KiB | Chiave dei dati, cifrata una volta per ogni frase |
| 16 MiB | Dati |

Una frase non cifra i dati: apre la chiave che li cifra. Si può quindi avere più di una frase, e cambiarne una senza riscrivere il disco.

## Uso

```rust
let mut header = Header::read(&mut disk)?;
let key = header.unlock(&mut disk, phrase, max_memory)?;
let volume = EncryptedDisk::new(disk, &header, &key)?;
```

`EncryptedDisk` è un `Disk` come gli altri: filesystem e servizi non sanno che sotto i dati sono cifrati. `Header::repair` riscrive l'intestazione rovinata, se l'altra è intera.

## Provarlo con Linux

Con `cryptsetup` installato, `cargo test --release -p nova-encrypted-volume` confronta i due programmi nei due sensi, su file temporanei e senza privilegi. Senza `cryptsetup` quelle prove si saltano, e resta l'impronta di un volume che `cryptsetup` ha già aperto.

`cargo run --release -p nova-encrypted-volume --example velocita` misura quanto costano una frase e la cifratura. In un contenitore Linux con quattro processori: circa 0,9 secondi per una frase con 256 MiB e tre passaggi, circa 800 MiB/s in scrittura e 1300 in lettura. **Non sono misure di NOVA OS**: i suoi servizi non usano ancora le istruzioni AES del processore, e senza di esse lo stesso computer cifra circa 110 MiB/s.

## Che cosa manca

- Il servizio che apre il volume, l'installazione e la schermata per la frase.
- Aggiungere, cambiare e togliere una frase.
- La revisione di un esperto: fino ad allora è sperimentale.
