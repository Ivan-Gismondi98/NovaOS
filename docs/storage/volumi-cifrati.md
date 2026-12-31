# Volumi cifrati

NOVA OS può cifrare documenti, applicazioni e preferenze nel formato LUKS2, quello di Linux. Si sceglie durante l'[installazione](../boot/supporto.md#documenti-cifrati), e a ogni accensione serve la frase. **È sperimentale e provato solo in QEMU.** Le tappe sono nella [decisione 0354](../decisions/0354-disco-cifrato-luks2.md).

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

## All'accensione

1. Il gestore dei volumi riconosce i dati cifrati, e il sistema avvia solo lo schermo con ciò che gli serve.
2. La schermata chiede la frase. Accetta anche la chiave di recupero, con o senza trattini.
3. Un processo a parte la prova, usando per circa un secondo molta memoria, e poi finisce.
4. Con la chiave giusta il sistema ricomincia da capo con i dati aperti, e mostra il solito accesso.

Dettagli nella [decisione 0357](../decisions/0357-installazione-cifrata.md).

## Cambiare la frase

Nella schermata dell'accensione, **Cambia la frase** chiede quella attuale e due volte quella nuova, poi apre i dati. Chi l'ha dimenticata scrive al suo posto la chiave di recupero, che resta valida. I dati non si riscrivono, e se il computer si spegne a metà vale la frase di prima o già quella nuova. **Chi ha una copia del disco fatta prima del cambio la apre ancora con la frase vecchia.** Dettagli nella [decisione 0400](../decisions/0400-cambio-della-frase-e-riparazione.md).

Se il computer non si avvia, il [supporto](../boot/supporto.md) apre i documenti con la frase o con la chiave di recupero, li copia e li corregge.

RustySecurity, in **Protezioni**, dice se il disco è cifrato.

## Uso della libreria

```rust
let mut header = Header::read(&mut disk)?;
let key = header.unlock(&mut disk, phrase, max_memory)?;
let volume = EncryptedDisk::new(disk, &header, &key)?;
```

`EncryptedDisk` è un `Disk` come gli altri: filesystem e servizi non sanno che sotto i dati sono cifrati. `Header::repair` riscrive l'intestazione rovinata, se l'altra è intera. `Header::replace` cambia una frase.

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

- I dischi esterni cifrati.
- Cifrare un sistema già installato: va reinstallato.
- Le istruzioni AES dei processori ARM64.
- Cambiare la chiave di recupero, e avere più di una frase.
- La revisione di un esperto: fino ad allora è sperimentale.
