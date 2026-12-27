# 0191 — Dischi interni collegati a computer acceso

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto
- **Riferimenti:** specifica, cap. 10 e 11; decisioni [0114](0114-dischi-esterni.md) e [0185](0185-schede-a-computer-acceso.md)

## Contesto

Un disco NVMe o VirtIO collegato a computer acceso riceveva un driver, ma nessuno lo usava. Peggio: se il suo driver non partiva, il programma iniziale lo scambiava per il disco del sistema e fermava tutto.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Uso del disco | **Come una chiavetta** | Si vede, si apre e si prepara con ciò che esiste già. I suoi volumi, preparati da altri, restano separati da quelli del sistema |
| | Tra i dischi del sistema | Un disco sconosciuto raggiungerebbe il gestore da cui dipende l'avvio |
| Come riconoscerlo | **Dal momento in cui il kernel lo consegna** | Non serve fidarsi del contenuto del disco |
| | Dal tipo di alloggiamento | Anche il disco del sistema può essere in un alloggiamento che accetta sostituzioni |
| Copia del sistema su un disco aggiunto | **Mai usata per l'avvio in corso** | Un disco inserito dopo non deve poter sostituire quello avviato |

## Decisione

Come descritto in [Dischi esterni](../storage/dischi-esterni.md#dischi-interni-collegati-a-computer-acceso) e [Gestore dei dispositivi](../drivers/gestore-dei-dispositivi.md#dispositivi-collegati-e-tolti).

## Conseguenze

- Un disco aggiunto che non funziona viene abbandonato, senza conseguenze per il sistema.
- Al riavvio del computer lo stesso disco è già presente, e quindi non è più tra quelli esterni.
- Chi avvia il gestore dei dispositivi riceve, con l'annuncio di un driver, un canale per usarlo.

## Verifica

Scenario `schede-a-caldo`, con un disco NVMe. **Un controller SATA aggiunto con i suoi dischi non è provato:** QEMU non permette di collegare un disco a un controller SATA aggiunto a computer acceso.
