# 0004 — Protocollo di avvio e proprietà iniziale della memoria

- **Stato:** Approvata
- **Data:** 2026-12-26
- **Approvata da:** responsabile del progetto, con il piano della Fase 2
- **Riferimenti:** specifica, cap. 4.3 e 10.2; DO, cap. 6 (Fase 2)

## Contesto

Il cap. 10.2 chiede una struttura stabile, versionata e indipendente dal bootloader. Il DO chiede di documentare passaggio dei dati, framebuffer, memoria iniziale e tabelle del firmware.

## Decisione

| Tema | Scelta |
|---|---|
| Passaggio dei dati | Una struttura NOVA di dimensione fissa, con versione e dimensione e senza puntatori. Il kernel la copia, la valida e da quel momento usa solo la copia |
| Versioni | Ogni modifica della struttura cambia il numero di versione; il kernel rifiuta quelle diverse dalla propria |
| Framebuffer | Facoltativo. Il kernel deve funzionare con la sola seriale |
| Memoria iniziale | Nessun allocatore: solo aree fisse nell'immagine del kernel, compreso lo stack. Nessuna pagina viene assegnata prima della Fase 3 |
| Memoria del loader | Non si riusa finché il kernel non ha sostituito tutto ciò che contiene, comprese le tabelle di pagina |
| Tabelle ACPI | Si riceve solo l'indirizzo della RSDP, accettato se si trova in memoria del firmware e se le somme di verifica sono corrette. L'interpretazione delle tabelle viene dopo |
| Codice `unsafe` | Solo in `nova-hal`, nel punto di ingresso, nella lettura dei dati del loader e in quella della memoria fisica. `nova-boot-protocol` lo vieta |

I dettagli sono nella [descrizione del protocollo](../boot/protocollo-di-avvio.md).

## Alternative

- **Usare direttamente le strutture di Limine:** meno codice, ma tutto il kernel dipenderebbe dal loader.
- **Struttura con puntatori ed elenchi di lunghezza variabile:** nessun limite fisso, ma ogni puntatore andrebbe controllato e resterebbe legato alla memoria del loader.

## Conseguenze

- I limiti sono 256 aree di memoria, 16 moduli e 256 byte di parametri. Se la mappa supera il limite, il kernel si ferma con un messaggio.
- La struttura occupa circa 7 KiB.
- La scelta è reversibile: il protocollo è interno al progetto e non è ancora distribuito.

## Verifica

I test di `nova-boot-protocol` girano su Linux e alterano un dato valido alla volta. `cargo nova scenarios` verifica il percorso completo in QEMU.
