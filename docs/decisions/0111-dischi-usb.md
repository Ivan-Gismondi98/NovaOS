# 0111 — Dischi USB

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** DO, Fasi 8 e 15; decisioni [0015](0015-dispositivi-a-blocchi.md), [0023](0023-parti-dei-dischi.md) e [0110](0110-tastiere-e-mouse-usb.md); specifiche USB Mass Storage Bulk-Only Transport e SCSI

## Contesto

Copie di sicurezza, installazione e scambio di file richiedono chiavette e dischi esterni. Il controller che li collega è lo stesso di tastiere e mouse, e appartiene a un solo driver.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Processi | **Nello stesso driver del controller** | Un disco lento non blocca la tastiera, perché ogni comando procede a passi. Nessun protocollo nuovo tra processi |
| | Un processo per ogni disco | Isolerebbe la lettura delle risposte del disco, che però è breve e senza codice `unsafe`. Richiede un gestore per dispositivi che non sono PCI |
| Accesso | **La prima richiesta lega un canale all'input oppure ai dischi** | Il servizio grafico riceve i tasti e non deve raggiungere i dischi |
| Dati | **Copiati in una memoria del driver** | Il controller pone limiti alla posizione dei dati, e così non raggiunge mai la memoria dei client. La copia costa poco rispetto alla velocità dell'USB |
| | Trasferiti direttamente, come per NVMe | Più veloce, ma richiede di dividere ogni richiesta secondo quei limiti |
| Trasporto | **Bulk-Only** | Lo offrono quasi tutte le chiavette, anche quelle che preferiscono UAS |
| Disco tolto | **I canali si chiudono, e un disco ricollegato è nuovo** | Potrebbe essere stato modificato altrove: continuare come prima rovinerebbe i dati |

## Decisione

Il driver `usb` riconosce anche i dischi e li consegna con il protocollo `nova_block::removable`; il loro uso segue lo stesso protocollo di ogni altro disco. La parte comune ai driver dei dischi diventa `drivers/nova-disk-server`.

`nova-driver` permette di rispondere più tardi a un client, di accettare più protocolli e di chiudere un canale.

I dischi collegati non vengono aperti da soli. Come mostrarli, chi può usarli e quali applicazioni li raggiungono sono scelte della parte grafica e dei permessi.

## Conseguenze

- Un disco USB non viene mai scambiato per quello del sistema, che si cerca solo tra NVMe e VirtIO.
- L'avvio e l'installazione da una chiavetta richiedono altro lavoro.
- **Nessun disco vero è stato provato.** Farlo richiede un'autorizzazione esplicita e un disco senza dati da conservare.

## Verifica

Prove di `drivers/nova-usb-storage` su Linux; scenari `chiavetta`, `disco` e `disco-nvme` in QEMU.
