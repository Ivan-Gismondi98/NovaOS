# Memoria condivisa

Due programmi possono usare le stesse pagine e un driver può farle raggiungere al proprio dispositivo. Così molti dati passano dal disco a un programma senza copie intermedie. Le scelte e i motivi sono nella [decisione 0016](../decisions/0016-memoria-condivisa.md).

## Uso

| Chiamata | Effetto |
|---|---|
| `CreateMemory` | Crea memoria azzerata, di dimensione fissa, e ne restituisce l'handle |
| `MapMemory` | La rende accessibile al programma, tutta intera, in sola lettura o anche in scrittura |
| `Unmap` | La toglie al programma, sempre per intero |
| `AttachMemory` | La fa raggiungere a un dispositivo in uso e restituisce l'indirizzo da comunicargli |
| `DetachMemory` | La toglie al dispositivo |

L'handle passa ad altri con un messaggio. I diritti `READ` e `WRITE` stabiliscono che cosa può farne chi lo riceve; `READ` serve sempre. La memoria non è mai eseguibile.

La memoria esiste finché un handle, un programma o un dispositivo la usa, anche dopo la fine di chi l'ha creata. Le pagine contano nel limite del creatore.

## Regole per i programmi

- **L'altro può cambiarla in ogni momento.** Prima si copiano i dati, poi si controlla la copia. `nova-rt` non ne offre riferimenti Rust per questo motivo.
- **Revocare un handle non toglie la memoria a chi l'ha già resa accessibile.** Per dati che non devono più cambiare serve una copia.
- **Le chiamate al kernel la rifiutano** come origine o destinazione di dati, con l'errore `Address`.
- **Prima di `DetachMemory`** il dispositivo deve aver concluso le richieste che la usano. Se l'isolamento è attivo, quelle rimaste vengono rifiutate.

## Limiti

| Risorsa | Limite |
|---|---|
| Dimensione | da 4 KiB a 4 MiB, multipla di 4 KiB, contigua in memoria fisica |
| Aree speciali accessibili a un processo: registri, memoria dei dispositivi e memoria condivisa | 64 |
| Aree di memoria di un dispositivo in uso | 64 |

Senza unità di isolamento il dispositivo può raggiungere qualunque indirizzo: `DetachMemory` e il diritto di sola lettura non lo fermano. Vale quanto scritto in [Dispositivi](dispositivi.md#isolamento-della-memoria).

## Prove

Scenario `condivisa`, in QEMU:

- due programmi leggono e scrivono le stesse pagine, che restano intatte dopo la fine del creatore;
- scrittura rifiutata senza il diritto, dimensioni, indirizzi e handle errati, rimozione parziale, limite di 64 aree;
- un programma che scrive in memoria di sola lettura, o legge memoria già tolta, viene fermato;
- alla fine non resta occupata nessuna pagina.

Scenario `iommu`: un dispositivo scrive nella memoria collegata, ma non in quella di sola lettura né in quella già tolta.

Riescono anche con il kernel ottimizzato; `condivisa` pure con 1 e 8 processori. Se il kernel accetta indirizzi condivisi nelle chiamate, o se `DetachMemory` non toglie l'accesso, le prove falliscono.
