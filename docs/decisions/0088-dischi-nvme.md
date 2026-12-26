# 0088 — Dischi NVMe

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** DO, Fasi 6 e 8; decisioni [0012](0012-dispositivi-e-driver.md), [0015](0015-dispositivi-a-blocchi.md) e [0082](0082-supporto-di-installazione.md); NVM Express Base Specification

## Contesto

NOVA OS leggeva solo dischi virtuali VirtIO. Quasi tutti i computer recenti hanno un disco NVMe: senza un driver il sistema non può partire da un computer vero.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Programma | **Lo stesso driver dei dischi VirtIO, che riconosce il tipo di disco** | Avvio, installazione e riparazione restano invariati. Client, memoria e parti di un disco hanno una sola realizzazione, già provata |
| | Un driver separato | Meno codice in ogni processo, ma chi avvia il sistema deve cercare e contare i dischi di due driver |
| Protocollo | **Libreria propria, `drivers/nova-nvme`** | Servono pochi comandi. È separata dal sistema e si prova su Linux |
| | Una libreria esterna | Va adattata a memoria e interrupt concessi dal kernel, che sono la parte delicata |
| Richieste | **Una alla volta** | È ciò che prevede oggi il protocollo dei dischi. Più richieste insieme richiedono di cambiarlo e vanno misurate su un disco vero |
| Settori | **Solo da 512 byte** | È il formato più comune. Quelli da 4096 richiedono modifiche al protocollo e al filesystem: il driver rifiuta il disco e lo scrive nel registro |

## Decisione

Il driver `disco` accetta i dispositivi PCI di classe 01.08 con interfaccia 02. Usa il primo spazio di dati attivo, due code e un interrupt. Alla chiusura avvisa il disco, che può mettere al sicuro ciò che conserva in memoria.

I registri, prima in `nova-virtio`, diventano la libreria comune `drivers/nova-registers`.

## Conseguenze

- Il sistema installato parte da un disco NVMe simulato, senza altre modifiche.
- **Nessun disco vero è stato provato.** Farlo richiede un'autorizzazione esplicita e un computer senza dati da conservare.
- Un processo del driver contiene anche il codice dell'altro tipo di disco, che non usa.

## Verifica

Prove di `drivers/nova-nvme` su Linux; scenari `disco-nvme` e `installazione-nvme` in QEMU.
