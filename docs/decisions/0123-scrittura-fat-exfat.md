# 0123 — Scrittura su FAT ed exFAT

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** aggiorna la [0114](0114-dischi-esterni.md) e la [0116](0116-exfat.md), che prevedevano la sola lettura

## Contesto

Le chiavette usano quasi sempre FAT32 o exFAT. NOVA OS le leggeva soltanto: non si poteva copiarvi un file.

Questi formati non registrano le modifiche in corso. Se la chiavetta viene tolta durante una scrittura, nessun programma può garantire che resti tutto a posto.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Codice | **Estendere `nova-fat`** | Legge già questi dischi, controlla ogni valore e non ha dipendenze |
| | Una libreria esistente, come `fatfs` | Non comprende exFAT, e servirebbero due letture diverse dello stesso disco |
| Interruzioni | **Scrivere in un ordine che protegge gli altri file** | Al massimo resta spazio occupato da nessuno, che un controllo del disco recupera |
| | Scrivere senza un ordine | Un'interruzione potrebbe mescolare due file |
| Modifiche in sospeso | **Volume segnato come non chiuso finché ce ne sono** | È il segnale previsto dai due formati: un altro sistema propone di controllarlo |
| Accesso | **In scrittura solo se il programma lo chiede e nessuno usa il volume** | Aprire una chiavetta per guardarla non deve modificarla |
| Nomi | **Rifiutare quelli che Windows non accetta** | Il file non si potrebbe aprire né eliminare su un altro computer |

## Decisione

Come descritto in [Filesystem](../storage/filesystem.md#fat-ed-exfat) e [Dischi esterni](../storage/dischi-esterni.md).

## Conseguenze

- I permessi e il proprietario dei file non si conservano: i due formati non li prevedono.
- Riparare un volume danneggiato resta compito di altri sistemi.
- RustyFiles continua ad aprire i dischi in sola lettura finché non offre la rimozione sicura.

## Verifica

- Su Linux, modifiche casuali confrontate con un modello, su tutti i formati e con interruzioni in ogni punto; `fsck.fat` e `fsck.exfat` controllano i volumi ottenuti.
- [Prove con dati alterati](../development/prove-con-dati-alterati.md), bersagli `fat-scrittura` ed `exfat-scrittura`.
- Scenario `dischi-esterni` in QEMU, con lo stesso controllo a macchina spenta.
