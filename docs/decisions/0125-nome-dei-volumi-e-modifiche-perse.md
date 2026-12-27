# 0125 — Nome dei dischi esterni e modifiche perse

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** decisioni [0114](0114-dischi-esterni.md) e [0123](0123-scrittura-fat-exfat.md)

## Contesto

Un disco esterno si riconosceva solo dalla dimensione: con due chiavette uguali l'utente non sapeva quale stava aprendo o cancellando. Inoltre, se una chiavetta veniva tolta durante una scrittura, nessuno lo diceva.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi legge il nome | **Il gestore dei dischi esterni, senza aprire il volume** | Il nome serve prima di aprire. Il gestore è separato dai dischi del sistema, e legge pochi settori |
| | Il servizio dei file del volume | Andrebbe avviato per ogni disco collegato, e se ne possono usare solo due insieme |
| Nomi scelti da altri | **Senza caratteri di controllo e senza quelli che invertono il testo** | Un nome non deve poterne imitare un altro né alterare la riga che lo mostra |
| Chi si accorge delle modifiche perse | **Il servizio dei file, che sa se ne aveva in sospeso** | Togliere un disco già aggiornato non genera un avviso inutile |
| | Il gestore, per ogni disco tolto senza chiuderlo | Avviserebbe anche quando non si è perso nulla |

## Decisione

Come descritto in [Dischi esterni](../storage/dischi-esterni.md).

## Conseguenze

- Il nome aiuta a riconoscere un disco, ma non ne garantisce la provenienza: chiunque può sceglierlo.
- Se il servizio dei file si interrompe per un errore, l'avviso arriva comunque: non si può sapere a che punto fosse.
- L'avviso per l'utente e il nome nell'elenco dei dischi spettano all'interfaccia.

## Verifica

- Su Linux: volumi creati da `mkfs.ext4`, `mkfs.fat` e `ntfs-3g`, dischi vuoti, danneggiati e alterati a caso.
- Scenario `dischi-esterni` in QEMU, con un disco tolto durante una scrittura.
