# Memoria condivisa

Due programmi possono usare le stesse pagine e un driver può farle raggiungere al proprio dispositivo. Così molti dati passano dal disco a un programma senza copie intermedie. Le scelte e i motivi sono nella [decisione 0016](../decisions/0016-memoria-condivisa.md).

## Uso

| Chiamata | Effetto |
|---|---|
| `CreateMemory` | Crea memoria azzerata, di dimensione fissa, e ne restituisce l'handle |
| `MapMemory` | La rende accessibile al programma, tutta intera, in sola lettura o anche in scrittura |
| `Unmap` | La toglie al programma, sempre per intero |
| `AttachMemory` | La fa raggiungere a un dispositivo in uso e restituisce l'indirizzo da comunicargli |
| `GetMemoryAddress` | Restituisce l'indirizzo per il dispositivo di un punto della memoria collegata |
| `DetachMemory` | La toglie al dispositivo |

L'handle passa ad altri con un messaggio. I diritti `READ` e `WRITE` stabiliscono che cosa può farne chi lo riceve; `READ` serve sempre. Questa memoria non è mai eseguibile.

La memoria esiste finché un handle, un programma o un dispositivo la usa, anche dopo la fine di chi l'ha creata. Le pagine contano nel limite del creatore.

## Pagine da condividere

Un processo con l'opzione [`CAN_PLACE`](processi.md#programmi-di-altri-sistemi) può usare anche una memoria diversa, pensata per programmi di altri sistemi. Il motivo è nella [decisione 0323](../decisions/0323-programmi-che-collaborano.md).

| Chiamata | Effetto |
|---|---|
| `CreatePages` | Crea fino a 64 GiB di pagine, nessuna ancora occupata |
| `PlacePages` | Ne mette una parte a un indirizzo scelto dal programma. Si toglie con `Unmap` e si cambia con `ProtectMemory`, anche solo in parte |
| `SealPages` | Ne rende definitivo il contenuto: nessuno può più modificarlo, e si può eseguire. Fallisce finché qualcuno potrebbe ancora scriverci. Il motivo è nella [decisione 0327](../decisions/0327-codice-in-comune-tra-i-processi.md) |

Ogni pagina si occupa, azzerata, la prima volta che qualcuno la usa, e conta a chi ha creato la memoria. La copia di un processo continua a usare le stesse pagine. `WaitAddress` e `WakeAddress` lì valgono tra processi diversi, anche se gli indirizzi non coincidono. Le chiamate al kernel accettano questa memoria: i dati si copiano prima di controllarli. Non può raggiungerla nessun dispositivo.

## Memoria grande

Fino a 4 MiB la memoria è un solo blocco contiguo: a un dispositivo basta un indirizzo. Oltre, è formata da blocchi contigui di 2 MiB, ciascuno con il proprio indirizzo, che il driver chiede con `GetMemoryAddress`. Un driver che non lo fa deve rifiutare memoria più grande di 4 MiB: chiederebbe al dispositivo di usare memoria di altri.

Processori e unità di isolamento descrivono ogni blocco con una sola pagina da 2 MiB, quando possono. Così un'immagine 4K, di 32 MiB, si rende accessibile con 16 voci invece di 8100.

## Regole per i programmi

- **L'altro può cambiarla in ogni momento.** Prima si copiano i dati, poi si controlla la copia. `nova-rt` non ne offre riferimenti Rust per questo motivo.
- **Revocare un handle non toglie la memoria a chi l'ha già resa accessibile.** Per dati che non devono più cambiare serve una copia.
- **Le chiamate al kernel la rifiutano** come origine o destinazione di dati, con l'errore `Address`.
- **Prima di `DetachMemory`** il dispositivo deve aver concluso le richieste che la usano. Se l'isolamento è attivo, quelle rimaste vengono rifiutate.

## Limiti

| Risorsa | Limite |
|---|---|
| Dimensione | da 4 KiB a 128 MiB, multipla di 4 KiB |
| Aree speciali accessibili a un processo: registri, memoria dei dispositivi e memoria condivisa | 256 |
| Aree di memoria di un dispositivo in uso | 64 |

Senza unità di isolamento il dispositivo può raggiungere qualunque indirizzo: `DetachMemory` e il diritto di sola lettura non lo fermano. Vale quanto scritto in [Dispositivi](dispositivi.md#isolamento-della-memoria).

## Prove

Scenario `condivisa`, in QEMU:

- due programmi leggono e scrivono le stesse pagine, che restano intatte dopo la fine del creatore;
- scrittura rifiutata senza il diritto, dimensioni, indirizzi e handle errati, rimozione parziale, limite di 256 aree;
- un'immagine 4K passa da un programma all'altro, che la rilegge per intero, anche dopo una modifica e la fine del creatore. Prende il posto di aree piccole già tolte;
- un programma che scrive in memoria di sola lettura, o legge memoria già tolta, viene fermato;
- alla fine non resta occupata nessuna pagina.

Le pagine da condividere si provano nello scenario `servizi`: due processi si alternano a indirizzi diversi, uno è la copia dell'altro, e si rifiutano diritti mancanti e intervalli errati.

Scenario `iommu`: un dispositivo scrive nella memoria collegata, ma non in quella di sola lettura né in quella già tolta. Scrive alla fine di ogni blocco di un'immagine 4K, senza toccare il resto.

Scenario `disco`: il driver rifiuta memoria non contigua.

Riescono anche con il kernel ottimizzato; `condivisa` pure con 1 e 8 processori. Se il kernel accetta indirizzi condivisi nelle chiamate, o se `DetachMemory` non toglie l'accesso, le prove falliscono.
