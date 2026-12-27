# 0114 — Dischi esterni nelle sessioni

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, regola sul partizionamento; DO, Fasi 7 e 8; decisioni [0024](0024-gestore-dei-volumi.md) e [0111](0111-dischi-usb.md)

## Contesto

Il driver USB riconosce le chiavette, ma nessuno ne mostrava i file. Quasi tutte hanno un filesystem FAT o exFAT e spesso una tabella delle partizioni MBR.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Gestore | **Un secondo processo dello stesso programma** | Un disco lento o preparato per causare un guasto non tocca i volumi del sistema |
| | Lo stesso processo dei volumi del sistema | Meno memoria, ma il gestore attende il driver mentre legge le partizioni |
| Scritture | **Sola lettura** | FAT non ha un registro delle modifiche: una chiavetta tolta durante una scrittura può perdere anche altri file. Prima servono la rimozione sicura e un avviso all'utente |
| | Lettura e scrittura | Rischio per i dati dell'utente senza un'interfaccia che lo protegga |
| Filesystem | **Libreria propria, in sola lettura** | Poche centinaia di righe, provate con volumi creati da altri strumenti, senza codice che scrive |
| | `fatfs` | Diffusa, ma progettata per leggere e scrivere, con un'interfaccia diversa da quella dei nostri filesystem |
| Partizioni | **MBR e dischi senza partizioni, solo per quelli esterni** | I dischi del sistema restano limitati a GPT |
| Accesso | **Solo la sessione** | Decide lei che cosa concedere alle applicazioni, con il permesso `dischi-esterni` già previsto |
| Percorso | **`attach_folder` nella libreria standard** | I programmi ordinari usano `std::fs`, senza un secondo modo di leggere i file |

## Decisione

Come descritto in [Dischi esterni](../storage/dischi-esterni.md). Il protocollo è provvisorio.

Il gestore si avvia solo se il computer ha un controller USB. Occupa al massimo 14 MiB, sottratti alla sessione.

## Conseguenze

- Nessuna operazione di NOVA OS può danneggiare un disco esterno. La [decisione 0115](0115-copie-automatiche.md) aggiunge la scrittura sui volumi ext4.
- **Le chiavette exFAT, comuni oltre i 32 GB, non si aprono.** Aggiunto in seguito, con la [decisione 0116](0116-exfat.md).
- Le copie di sicurezza su un disco esterno richiedono la scrittura, quindi una nuova decisione.

## Verifica

Prove di `storage/nova-fat` e `storage/nova-partition` su Linux; scenari `dischi-esterni` e `interazione-usb` in QEMU.
