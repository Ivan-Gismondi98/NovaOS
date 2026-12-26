# 0024 — Gestore dei volumi

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** roadmap, Fase 8 (gestione di volumi e montaggi, diagnostica); decisioni [0011](0011-avvio-e-servizi.md), [0019](0019-servizio-dei-file.md) e [0023](0023-parti-dei-dischi.md)

## Contesto

Il servizio dei file usa una partizione. Serve chi trovi le partizioni, avvii i servizi, li controlli e dica in che stato sono i dischi.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Servizi dei file | **Uno per ogni volume in uso** | Un filesystem danneggiato, o costruito per ingannare, resta isolato |
| | Uno solo per tutti | Meno memoria, ma un errore ferma tutti i volumi |
| Percorsi | **Nessun albero comune: chi apre un volume riceve un canale** | Come per tutti gli altri permessi, si raggiunge solo ciò che si è ricevuto |
| | Montaggio in un albero unico, come in Unix | Ogni programma vedrebbe tutto e servirebbe un secondo sistema di permessi. I programmi con `std` hanno già il proprio albero, composto dalle cartelle ricevute |
| Riavvio di un servizio | **Alla prossima richiesta** | I client devono comunque ricollegarsi. Nessun servizio attivo senza motivo |
| | Subito | Lavoro inutile se nessuno usa più il volume |
| Riconoscere un volume | **Identificatore della partizione** | Non cambia con la posizione del disco |

## Decisione

Come descritto in [Volumi](../storage/volumi.md). Il protocollo è provvisorio.

## Conseguenze

- Ogni volume in uso occupa fino a 6 MiB.
- Chi usa un file durante un'interruzione perde il canale e deve riaprirlo.
- Un volume copiato per intero non si può usare insieme all'originale.

## Verifica

`cargo nova run --scenario volumi` e le prove di `storage/nova-volumes`.
