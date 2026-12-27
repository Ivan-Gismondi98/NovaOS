# 0016 — Memoria condivisa

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 11.5; DO, cap. 6 (Fase 8); decisioni [0010](0010-handle-e-messaggi.md), [0014](0014-isolamento-dei-dispositivi.md) e [0015](0015-dispositivi-a-blocchi.md)

## Contesto

Un messaggio porta al massimo 1024 byte: per i file servono trasferimenti più grandi, senza una copia a ogni passaggio.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Forma | Oggetto del kernel, ceduto con un handle | Diritti, revoca e limiti sono quelli già in uso |
| Diritti | `READ` e `WRITE` separati, mai esecuzione | Chi deve solo leggere non può modificare |
| Dimensione | Fissa, fino a 4 MiB | Nessuno può togliere pagine mentre un altro le usa |
| Pagine | Contigue, assegnate alla creazione | Un dispositivo le usa con un solo indirizzo; un accesso non fallisce per memoria esaurita |
| Dispositivi | Il driver collega la memoria del proprio client | I dati vanno dal disco al programma senza copie |
| Chiamate al kernel | Non accettano indirizzi condivisi | Il contenuto potrebbe cambiare tra il controllo e l'uso |
| Costo | A carico di chi crea | Chi riceve non può essere portato al limite da altri |

La dimensione massima e la contiguità sono state estese dalla decisione [0054](0054-memoria-condivisa-grande.md).

## Conseguenze

- La revoca di un handle non toglie la memoria già resa accessibile.
- La memoria contigua può mancare anche con pagine libere: la richiesta riceve un errore e il programma può chiederne meno.
- Un programma può trattenere la memoria di un altro finché la usa.

## Alternative

- **Messaggi più grandi:** due copie per ogni dato e più memoria occupata nel kernel.
- **Pagine sparse:** meno problemi di spazio contiguo, ma richieste ai dispositivi più complesse. Si potrà aggiungere senza cambiare i programmi.
- **Memoria ridimensionabile:** chi la riduce potrebbe far interrompere gli altri programmi.

## Verifica

Scenari `condivisa` e `iommu`, test di `nova-iommu` e `nova-abi`.
