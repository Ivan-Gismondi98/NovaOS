# 0012 — Dispositivi e driver

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 11; DO, cap. 6 (Fase 7)

> La decisione [0112](0112-dischi-sata.md) aggiunge gli interrupt MSI e permette di riusare, con l'isolamento attivo, i dispositivi senza ripristino.

## Contesto

La specifica approva un modello misto, con driver nel kernel e in programmi isolati, e chiede di partire dai dispositivi virtuali. Restano da scegliere la collocazione dei primi driver e il modo in cui ricevono le risorse.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Primi driver | In programmi isolati | Un errore ferma il driver e non il sistema |
| Nel kernel | Configurazione PCI, interrupt, memoria condivisa e ripristino | Sono le parti che un errore renderebbe pericolose per tutti |
| Risorse | Concesse una alla volta tramite handle, con uso esclusivo | Un driver raggiunge solo il proprio dispositivo |
| Accesso del dispositivo alla memoria | Diritto separato | Senza IOMMU equivale ad accedere a tutta la memoria: deve essere una scelta visibile |
| Interrupt | MSI-X, collegati a eventi | Si attendono come ogni altro oggetto e non dipendono dalle linee della scheda madre |
| Fine di un driver | Ripristino del dispositivo prima di riusare la memoria | Un trasferimento in corso potrebbe scrivere nella memoria di altri |
| Dispositivi senza ripristino | Memoria non riutilizzata e dispositivo spento | Si perde un dispositivo, non l'integrità del sistema |
| Dispositivi virtuali | VirtIO 1.x, con una libreria propria | Interfaccia pubblica, uguale su più macchine virtuali; serve poco codice, senza dipendenze |

La descrizione è in [Dispositivi](../kernel/dispositivi.md).

## Alternative

- **Driver nel kernel:** più veloci, ma un errore compromette tutto. Restano possibili dove serviranno, come prevede la specifica.
- **Crate `virtio-drivers`:** maturo, con licenza MIT. Da riconsiderare se i dispositivi virtuali supportati aumentano.
- **Interrupt tradizionali (IOAPIC):** necessari per hardware meno recente, ma richiedono di interpretare il codice AML del firmware.

## Conseguenze

- Ogni interrupt risveglia un processo: per dispositivi molto veloci serviranno misure e, forse, un percorso diverso.
- Rilasciare un dispositivo dura almeno 100 ms.
- Senza isolamento della memoria i driver che la usano vanno considerati fidati: vedere la decisione [0014](0014-isolamento-dei-dispositivi.md).

## Verifica

Test di `nova-pci` e `nova-virtio` e scenario `dispositivi`.
