# 0115 — Copie di sicurezza automatiche

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto. La durata delle copie è approvata da lui
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 22.8; roadmap, Fase 15; decisioni [0077](0077-copie-di-sicurezza.md) e [0114](0114-dischi-esterni.md)

## Contesto

La libreria delle copie era pronta, ma nessuno la usava. Le copie fatte a mano si dimenticano, e fino alla decisione 0114 una sessione non raggiungeva i dischi esterni.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi esegue le copie | **Un programma avviato dalla sessione** | Vede solo la cartella di quell'utente, e la chiave si apre con la sua password |
| | Un servizio del sistema | Potrebbe copiare anche a sessione chiusa, ma dovrebbe leggere i file di tutti gli utenti |
| Diritti | **Cartella personale in sola lettura, dischi esterni e i soli segreti delle copie** | Un errore del programma non può rovinare i file da proteggere |
| Quando | **Una copia al giorno, se il disco è collegato** | Un file perso è vecchio al massimo di un giorno. Le parti uguali non si riscrivono |
| | A ogni collegamento | Chi collega spesso il disco avrebbe decine di copie quasi uguali |
| Disco | **Solo quello che contiene l'archivio dell'utente** | Gli altri si leggono per cercarlo, e non vengono mai modificati |
| Filesystem | **Solo ext4** | Ha un registro delle modifiche: un disco tolto durante la copia resta leggibile |
| | Anche FAT | Una chiavetta tolta nel momento sbagliato potrebbe perdere tutte le copie |
| Ordine | **Prima la copia nuova, poi l'eliminazione di quelle scadute** | Se lo spazio non basta, quelle precedenti restano |

## Decisione

Come descritto in [Copie di sicurezza](../storage/copie-di-sicurezza.md#copie-automatiche).

Il gestore dei dischi esterni accetta tre richieste nuove: `CHANGE` apre un volume ext4 anche in scrittura, `CLOSE` lo chiude dopo aver reso permanenti le modifiche, `SHARE` crea un altro canale. Solo la sessione le può usare.

Un volume ext4 si riconosce dall'identificatore scritto nel filesystem, invece che dalla tabella delle partizioni: due dischi preparati allo stesso modo non si confondono.

## Conseguenze

- **Un disco va prima formattato in ext4 con un altro sistema.** Formattarlo da NOVA OS richiede un'interfaccia che avvisi l'utente.
- Mentre una copia è in corso, chi legge lo stesso disco lo perde alla fine e deve riaprirlo.
- La scelta del disco e la chiave di recupero richiedono un'interfaccia: la libreria offre già le operazioni.

## Verifica

Prove di `storage/nova-backup-agent` e `storage/nova-partition` su Linux; scenario `copie` in QEMU.
