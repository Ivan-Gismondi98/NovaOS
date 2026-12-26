# Protocollo di avvio di NOVA OS

Contratto tra chi carica il kernel e il kernel stesso, versione 3. Il codice è in `boot/nova-boot-protocol`, che fa fede per nomi e valori dei campi.

## Percorso dei dati

```text
firmware UEFI → Limine → kernel/nova-kernel/src/limine.rs → RawBootInfo → validate() → BootInfo
```

1. Limine carica il kernel e risponde alle sue richieste.
2. Il modulo `limine` copia le risposte in `RawBootInfo`, la struttura NOVA.
3. `RawBootInfo::validate` controlla la struttura e restituisce `BootInfo`, l'unica forma usata dal resto del kernel.

Un futuro loader NOVA potrà produrre direttamente `RawBootInfo`.

## Contenuto

| Dato | Obbligatorio | Condizioni principali |
|---|---|---|
| Intestazione | Sì | Firma `NOVABOOT`, versione 3, dimensione esatta |
| Mappa della memoria | Sì | Al massimo 256 aree, in ordine di indirizzo, non vuote ed entro 52 bit. RAM libera e memoria del loader sono allineate a 4 KiB e non toccano altre aree. Esiste almeno un'area libera |
| Mappa diretta | Sì | Scostamento nella metà superiore dello spazio virtuale, allineato a 4 KiB |
| Posizione del kernel | Sì | Allineata a 4 KiB e contenuta in un'area di tipo "kernel e moduli" |
| Framebuffer | No | 32 bit per pixel, colori non sovrapposti, righe abbastanza lunghe, fuori dalla memoria assegnabile |
| RSDP | No | Dentro un'area di tabelle del firmware |
| Moduli | No | Al massimo 16, allineati, separati tra loro e dal kernel; nome ASCII fino a 32 byte |
| Data di avvio | No | Secondi dal 1970, tra il 2025 e il 2500 |
| Partizione di avvio | No | Identificatore GPT della partizione da cui viene il kernel. Indica [quale versione del sistema](versioni-del-sistema.md) è in esecuzione |
| Parametri di avvio | No | Testo ASCII stampabile fino a 256 byte |

Se manca o non è valido un dato obbligatorio, il kernel scrive il motivo sulla seriale e si ferma. Un dato facoltativo non valido viene ignorato e segnalato.

Gli indirizzi sono fisici, salvo la base virtuale del kernel. Per leggere la memoria fisica si somma lo scostamento della mappa diretta, che non copre le aree riservate o difettose.

Le informazioni sul processore non passano dal loader: il kernel le legge dal processore.

Il kernel scrive sulla seriale un riepilogo dei dati ricevuti. Della RSDP controlla anche firma e somme di verifica; le tabelle a cui rimanda sono descritte in [Interrupt e tempo](../kernel/interrupt-e-tempo.md). Il framebuffer viene riconosciuto ma non usato.

## Stato della macchina all'ingresso

Su x86-64 vale quello definito dal [protocollo Limine](https://github.com/Limine-Bootloader/limine-protocol/blob/trunk/PROTOCOL.md), revisione di base 6: modalità a 64 bit, interrupt disabilitati, un solo processore attivo, servizi di avvio del firmware conclusi.

Il kernel è un file ELF rilocabile, collegato negli ultimi 2 GiB dello spazio virtuale. Codice, dati costanti e dati modificabili stanno in segmenti distinti: nessuno è insieme scrivibile ed eseguibile. La base cambia a ogni avvio (KASLR).

La mappa diretta creata da Limine è invece scrivibile ed eseguibile. Il kernel la sostituisce subito dopo aver letto i dati di avvio: vedere [Memoria del kernel](../kernel/memoria.md).

Il punto di ingresso passa subito allo stack del kernel e chiama codice Rust con la convenzione System V, senza registri in virgola mobile.

## Parametri riconosciuti

`prova=<nome>` esegue una prova e chiude QEMU con il suo esito. I nomi sono quelli degli [scenari](../development/build-e-test.md#scenari). Le prove scrivono sulla porta usata da QEMU per chiudersi, quindi vanno usate solo lì.

`volume=<identificatore>` indica la partizione del sistema, letta dal [programma iniziale](../services/avvio-del-sistema.md). Quest'ultimo è il modulo di nome `sistema`: se manca, il kernel scrive i messaggi e resta in attesa.
