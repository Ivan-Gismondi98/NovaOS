# Memoria del kernel

All'avvio il kernel sostituisce le tabelle di pagina del loader con le proprie, ne recupera la memoria e prepara lo heap. Le scelte e i motivi sono nella [decisione 0005](../decisions/0005-memoria.md).

## Componenti

| Parte | Dove | Compito |
|---|---|---|
| `FrameAllocator` | `kernel/nova-memory` | Sceglie le pagine fisiche libere |
| `RangeAllocator` | `kernel/nova-memory` | Sceglie gli indirizzi virtuali liberi |
| `Budget` | `kernel/nova-memory` | Conta le pagine di ogni processo e quelle cedute ad altri |
| `AddressSpace` | `kernel/nova-hal` | Scrive le tabelle di pagina |
| `memory` | `kernel/nova-kernel` | Unisce le tre parti e offre `Pages`, un blocco di pagine che si libera da solo |
| `heap` | `kernel/nova-kernel` | Rende disponibili `Box`, `Vec` e le altre strutture di `alloc` |

`nova-memory` non contiene codice `unsafe`.

## Spazio virtuale

| Area | Permessi |
|---|---|
| Metà inferiore | Vuota nel kernel; ogni processo ha la propria, vedere [Processi](processi.md) |
| Mappa diretta: memoria libera e del loader | Lettura e scrittura |
| Mappa diretta: kernel, moduli, tabelle del firmware | Sola lettura |
| Mappa diretta: framebuffer | Lettura e scrittura, con scritture raggruppate |
| Area dinamica, 512 GiB: heap e blocchi di pagine | Decisi da chi li richiede |
| Kernel, codice | Lettura ed esecuzione |
| Kernel, costanti | Sola lettura |
| Kernel, dati e stack | Lettura e scrittura |

Nessuna pagina è insieme scrivibile ed eseguibile. Le aree riservate o difettose non sono mappate. L'area dinamica cambia posizione se la mappa diretta, scelta dal loader, occupa quella prevista.

## Memoria vicina

Nei computer con più CPU ogni CPU ha la propria memoria, e quella delle altre è più lenta. La tabella SRAT del firmware dice quali aree appartengono a ogni nodo. Le scelte e i motivi sono nella [decisione 0186](../decisions/0186-memoria-vicina.md).

- Una pagina nuova viene dal nodo del processore che la chiede. Se è pieno, dalla zona con più pagine libere: la memoria finisce solo quando finisce ovunque.
- Per i programmi conta chi usa la pagina per primo, perché è allora che viene assegnata.
- I blocchi contigui, per dispositivi e pagine grandi, partono sempre dagli indirizzi più bassi.
- Senza la tabella tutta la memoria è dello stesso nodo. Se è sbagliata la memoria resta corretta, solo meno vicina.

## Regole

- Una pagina fisica ha un solo proprietario: l'allocatore, le tabelle di pagina oppure un blocco `Pages`. Fanno eccezione le pagine che più processi hanno [in comune](processi.md#memoria): torna libera quella che tutti hanno restituito.
- Le pagine nuove sono azzerate prima dell'uso.
- Una pagina già usata e restituita si riassegna prima di una mai usata, se nella parte di memoria già usata è libera almeno una pagina su 16 ([decisione 0356](../decisions/0356-pagine-gia-usate.md)).
- `Pages` mette una pagina non mappata prima di ogni blocco. Il blocco successivo ha la propria, quindi anche un accesso oltre la fine viene di norma intercettato.
- Ordine dei blocchi: prima lo heap, poi la memoria. Il modulo `memory` non deve allocare nello heap.
- Chi gestisce un interrupt non deve allocare.

## Errori

| Situazione | Comportamento |
|---|---|
| Memoria insufficiente durante l'avvio | Panic con il motivo |
| Pagine o indirizzi esauriti in seguito | `Pages::new` restituisce un errore e rilascia ciò che aveva già preso |
| Heap esaurito | `try_reserve` restituisce un errore; `Vec::push` e `Box::new` causano un panic |
| Pagina restituita due volte o mai assegnata | Panic: indica un errore del kernel |
| Accesso vietato o a memoria assente | Eccezione, con indirizzo e tipo di accesso |

## Prove

Su Linux: assegnazione, esaurimento, blocchi contigui, doppie restituzioni, pagine in comune, nodi, unione degli intervalli, permessi, pagine grandi, confini degli indirizzi e annullamento delle mappe incomplete.

In QEMU, con gli [scenari](../development/build-e-test.md#scenari): `memoria` occupa tutte le pagine fisiche e verifica che siano distinte, poi alterna migliaia di allocazioni e controlla che nulla vada perso. `topologia` verifica che le pagine siano vicine a chi le chiede e che con un nodo pieno arrivino dall'altro. Gli altri provano un accesso vietato ciascuno.

Le prove sono state controllate alterando il codice: con la mappa diretta scrivibile, senza SMAP, senza aggiornare le traduzioni memorizzate dal processore o con pagine assegnate due volte, lo scenario corrispondente fallisce.

## Limiti attuali

- Le pagine già assegnate non cambiano nodo, e un programma non può sceglierlo.
- Al massimo 64 aree di nodi diversi: oltre, le altre restano del nodo precedente.
- Un solo spazio di indirizzamento.
- Lo heap non restituisce pagine; le tabelle di pagina vuote non vengono recuperate.
- Una pagina da 2 MiB non si può dividere.
- Manca lo swap. Il primo uso delle pagine e le copie dei processi sono in [Processi](processi.md#memoria).
