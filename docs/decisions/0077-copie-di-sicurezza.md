# 0077 — Copie di sicurezza

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto. La durata delle copie è approvata da lui
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 22.8; REV6, cap. 6; roadmap, Fase 15

## Contesto

La Fase 15 chiede copie cifrate su un disco esterno, con ripristino di una parte o di tutto. La specifica stabilisce che una copia sia indipendente dal computer, che la chiave di recupero si mostri una volta sola e che nulla si sovrascriva senza conferma. Lascia aperti formato, gestione delle chiavi e durata delle copie.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Formato | **File cifrati in una cartella, a parti di 1 MiB** | Funziona su qualsiasi filesystem. Una parte uguale si conserva una volta sola, quindi una copia nuova occupa solo ciò che è cambiato |
| | Immagine del disco | Copia anche lo spazio libero e non permette di ripristinare un solo file |
| | Un formato esistente, come quello di restic | Maturo, ma manca una libreria Rust piccola da usare nei programmi di NOVA OS |
| Parti | **Di dimensione fissa** | Semplici. Un inserimento all'inizio di un file grande fa copiare di nuovo tutto il file |
| | Scelte in base al contenuto | Risparmiano di più, ma le loro dimensioni aiutano a riconoscere un file noto |
| Chiave | **Casuale, cifrata con quella di recupero** | Cambiare la chiave di recupero non richiede di riscrivere le copie |
| Chiave di recupero | **160 bit in 36 caratteri, da scrivere su carta** | Nessuno può trovarla per tentativi, e un controllo riconosce gli errori di copiatura |
| | Password dell'utente | Più comoda, ma chi trova il disco può provarne molte |
| Copie automatiche | **Chiave dei dati conservata tra i segreti dell'utente** | Non serve la chiave di recupero ogni volta. Senza la password dell'utente resta illeggibile |
| Cifratura | **XChaCha20-Poly1305, nomi delle parti con BLAKE2b e una chiave** | Librerie già in uso. Il nome di una parte non rivela il contenuto |
| File illeggibili | **Si saltano e si dichiarano** | Un solo file non deve impedire di copiare gli altri |

## Decisione

Come descritto in [Copie di sicurezza](../storage/copie-di-sicurezza.md). La versione del formato è scritta nell'archivio.

**Durata: 90 giorni**, decisa da Il Señor il 26 dicembre 2026 al posto della proposta della specifica (7 giornaliere, 4 settimanali e 3 mensili). L'ultima copia completa resta anche dopo, perché altrimenti chi non collega il disco per tre mesi perderebbe tutto. La libreria indica le copie scadute; le elimina chi la usa.

## Conseguenze

- Chi perde la chiave di recupero e il computer perde le copie. L'interfaccia dovrà dirlo prima di crearle.
- Chi possiede il disco vede numero e dimensione delle parti, e quando sono state scritte.
- La libreria usa solo `std`: la stessa apre le copie anche su Linux.
- Una copia non sostituisce il ritorno alla versione precedente del sistema, e viceversa.

## Verifica

Prove di `storage/nova-backup`; `cargo nova run --scenario std`: copie, alterazioni e ripristino in NOVA OS, poi apertura e ripristino su Linux.
