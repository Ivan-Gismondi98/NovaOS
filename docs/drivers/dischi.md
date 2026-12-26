# Dischi

Un disco è una sequenza di settori da 512 byte. Chi lo usa parla sempre lo stesso protocollo, `drivers/nova-block`, qualunque sia il driver. Oggi ne esiste uno, `drivers/nova-disk-driver`, per il disco virtuale VirtIO di QEMU. Le scelte e i motivi sono nella [decisione 0015](../decisions/0015-dispositivi-a-blocchi.md).

**Il protocollo è provvisorio e lento:** ogni messaggio trasporta un solo settore. Non esistono ancora partizioni, filesystem e cache.

## Richieste

| Richiesta | Risposta |
|---|---|
| Descrizione | Numero di settori e sola lettura |
| Lettura di un settore | Il contenuto |
| Scrittura di un settore | Conferma |
| Svuotamento | Conferma: le scritture già confermate sono permanenti |

Una scrittura confermata può trovarsi ancora nella memoria del disco. **Solo lo svuotamento la rende permanente.**

| Esito negativo | Significato |
|---|---|
| `REFUSED` | Settore inesistente, disco in sola lettura o formato errato |
| `FAILED` | Il disco ha segnalato un errore. Dopo una scrittura il contenuto del settore è incerto |
| Canale chiuso | Il driver si è interrotto: serve un nuovo collegamento. Una scrittura senza risposta può essere avvenuta oppure no, e si può ripetere |

## Prove

Su Linux: formato di richieste e risposte, anche errate.

In QEMU, scenario `disco`, con l'[isolamento della memoria](../kernel/dispositivi.md#isolamento-della-memoria) attivo:

- lettura, 64 settori scritti e riletti, svuotamento;
- settori inesistenti, richieste errate e un settore che il disco non riesce a leggere;
- contenuto conservato con un nuovo driver;
- disco in sola lettura;
- a macchina spenta, `nova-dev` confronta ogni settore dei due dischi con quello atteso.

Riesce anche con il kernel ottimizzato e con 1 e 8 processori. Fallisce se il driver usa il settore sbagliato o ignora gli errori del disco.

## Limiti attuali

- Una richiesta alla volta e nessuna misura di velocità.
- Mancata alimentazione non simulata: la durata dopo lo svuotamento dipende dalla conferma del disco.
- Mancano TRIM, settori da 4096 byte, cambio di dimensione e dischi fisici (NVMe, SATA, USB).
- Un client autorizzato raggiunge tutto il disco.
