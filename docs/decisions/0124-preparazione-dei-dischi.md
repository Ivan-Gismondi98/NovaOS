# 0124 — Preparazione dei dischi esterni

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** decisioni [0077](0077-copie-di-sicurezza.md), [0114](0114-dischi-esterni.md) e [0123](0123-scrittura-fat-exfat.md)

## Contesto

Le copie di sicurezza richiedono un disco ext4, che Windows non sa creare. Un disco nuovo o danneggiato, inoltre, non si poteva usare senza un altro sistema.

La specifica chiede che nessuna operazione sulle partizioni avvenga senza anteprima, controlli e conferma esplicita.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Che cosa si prepara | **Il disco intero, con un solo volume** | È ciò che serve quasi sempre, e la domanda all'utente resta semplice |
| | Una singola partizione | Richiede di spiegare le partizioni all'utente |
| Formato per i file | **exFAT** | Lo usano Windows, macOS e Linux, senza il limite di 4 GiB per file |
| | FAT32 | Utile solo a dispositivi vecchi |
| Formato per le copie | **ext4** | È l'unico su cui le copie conservano tutto, anche dopo un'interruzione |
| Chi lavora | **Un processo separato, uno per disco** | Un disco lento o difettoso non ferma gli altri |
| Conferma | **La chiede la sessione; il gestore controlla che il disco sia ancora quello** | Il gestore non parla con l'utente, ma può rifiutare un disco sostituito nel frattempo |

## Decisione

Come descritto in [Dischi esterni](../storage/dischi-esterni.md#preparare-un-disco).

## Conseguenze

- Si possono preparare solo i dischi esterni: quelli del sistema non compaiono nell'elenco.
- **Cancellare non significa distruggere i dati.** I file precedenti si potrebbero recuperare con strumenti appositi, e l'interfaccia dovrà dirlo.
- Manca l'interfaccia, che dovrà mostrare il contenuto del disco e chiedere conferma.

## Verifica

- Su Linux, dischi da 16 MiB a 4 TiB, con interruzioni dopo ogni scrittura; `fsck.exfat` ed `e2fsck` controllano i volumi.
- Scenario `dischi-esterni` in QEMU.
