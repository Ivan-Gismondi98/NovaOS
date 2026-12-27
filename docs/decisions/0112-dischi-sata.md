# 0112 — Dischi SATA e interrupt MSI

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** DO, Fasi 8 e 15; decisioni [0012](0012-dispositivi-e-driver.md), [0014](0014-isolamento-dei-dispositivi.md), [0015](0015-dispositivi-a-blocchi.md) e [0111](0111-dischi-usb.md); specifiche PCI, Serial ATA AHCI 1.3.1 e ATA

## Contesto

Molti computer hanno dischi SATA, collegati a un controller della scheda madre. Quel controller invia soltanto interrupt MSI, che il kernel non gestiva, e di solito non prevede un ripristino proprio: secondo la decisione 0012, dopo il primo driver sarebbe rimasto spento fino al riavvio.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Interrupt | **MSI oltre a MSI-X, con un solo interrupt per dispositivo** | Basta ai driver attuali. Le impostazioni stanno nella configurazione PCI, che solo il kernel scrive |
| | Linee tradizionali | Richiedono di interpretare il codice AML del firmware |
| Dispositivi senza ripristino | **Con l'isolamento attivo passano al driver successivo** | Non raggiungono più nulla, e poi solo la memoria che il nuovo driver ottiene per loro |
| | Spenti fino al riavvio in ogni caso | Un errore del driver toglierebbe al sistema il proprio disco |
| Processi | **Un driver per controller, separato da quello di NVMe e VirtIO** | I dischi condividono i registri. Con il protocollo `removable`, già usato dai dischi USB, il numero di dischi può variare |
| Richieste | **Una alla volta per ogni controller** | È semplice da controllare. Code native e richieste contemporanee si valuteranno con misure |
| Disco che non risponde | **Si ripristina il collegamento, poi si controlla che il disco sia lo stesso** | Dopo una sostituzione, i dati di un disco finirebbero su un altro |

## Decisione

`kernel/nova-pci` imposta anche gli interrupt MSI. Se un dispositivo offre entrambi i tipi si usa MSI-X.

Quando un dispositivo senza ripristino ha avuto accesso alla memoria e il driver finisce:

- **senza isolamento** resta spento, e la memoria non viene riutilizzata, come prima;
- **con l'isolamento** torna disponibile. Il driver successivo deve ripristinare da sé il controller prima di chiedere memoria: `sata` e `usb` lo fanno.

`drivers/nova-ahci` contiene il protocollo, senza dipendere dal sistema; `drivers/nova-sata-driver` è il driver. Il sistema e l'ambiente di recupero cercano il proprio disco prima tra NVMe e VirtIO, poi tra i dischi SATA.

## Conseguenze

- Un dispositivo senza ripristino resta, tra un driver e l'altro, come il precedente lo ha lasciato: chi riceve un simile dispositivo si fida dei driver che lo hanno usato prima.
- Senza un'unità VT-d adatta, un errore del driver rende i dischi SATA inutilizzabili fino al riavvio.
- Un disco lento ritarda gli altri dello stesso controller, fino a 15 secondi per richiesta.
- Il gestore dei dispositivi passa da 2800 a 3100 pagine.
- **Nessun disco vero è stato provato.** Farlo richiede un'autorizzazione esplicita e un disco senza dati da conservare.

## Verifica

Prove di `nova-pci` e `nova-ahci` su Linux; scenari `disco-sata`, `installazione-sata`, `iommu` e `dispositivi` in QEMU.
