# 0014 — Isolamento della memoria dai dispositivi

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 11.5; DO, cap. 6 (Fase 7); decisione [0012](0012-dispositivi-e-driver.md)

## Contesto

Un driver è un programma isolato, ma il dispositivo che controlla può leggere e scrivere tutta la memoria. Per limitarlo serve l'unità del computer chiamata IOMMU: Intel VT-d, AMD-Vi e altre.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Prima unità | Intel VT-d, con tabelle da 3 o 4 livelli | QEMU la simula per intero, interrupt compresi |
| Regola di base | Tutto vietato, anche ai dispositivi che nessuno usa | Un permesso dimenticato si nota, un divieto dimenticato no |
| Separazione | Tabelle proprie per ogni uso di un dispositivo | Due driver non condividono nulla |
| Indirizzi | Il dispositivo usa quelli fisici, ma solo delle pagine condivise dal suo driver | Interfaccia dei driver uguale con e senza unità |
| Interrupt | Ammessi solo quelli assegnati, e solo dal dispositivo giusto | Un interrupt è una scrittura in memoria: senza controllo si potrebbe simulare quello di altri |
| Memoria delle tabelle | Contata tra le pagine del programma | Un driver non consuma memoria del sistema oltre il proprio limite |
| Unità assente o non adatta | Il sistema funziona e lo segnala; i driver con accesso alla memoria devono essere fidati | È il comportamento precedente, ora dichiarato all'avvio |
| Firmware con più unità o aree riservate | Isolamento non attivato | Un'attivazione parziale darebbe una falsa sicurezza |

La descrizione è in [Dispositivi](../kernel/dispositivi.md).

## Alternative

- **Indirizzi propri per ogni dispositivo:** nasconderebbe ai driver gli indirizzi fisici e permetterebbe aree più grandi di quelle contigue. Richiede un secondo gestore di indirizzi: si potrà aggiungere senza cambiare i driver, che già ricevono l'indirizzo dal kernel.
- **Rifiutare i driver se l'unità manca:** più prudente, ma escluderebbe molti computer. Va deciso prima di accettare driver di terzi.

## Conseguenze

- Ogni modifica scarta tutte le copie delle tabelle nell'unità: semplice, ma da misurare con dispositivi veloci.
- Più unità e aree riservate, frequenti sui computer reali, sono gestite dalla decisione [0166](0166-piu-unita-e-aree-riservate.md).
- AMD-Vi richiede un secondo modulo con la stessa funzione.

## Verifica

test di `nova-iommu` e `nova-acpi`, scenari `iommu` e `driver`.
