# 0018 — Filesystem della prima versione

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 12; DO, cap. 6 (Fase 8) e cap. 8; REV15

## Contesto

La specifica esclude un filesystem proprietario e chiede di scegliere una base esistente dopo una valutazione tecnica e legale. La regola del progetto vuole programmi in Rust, quindi conta soprattutto **quale implementazione Rust esiste davvero**, oltre al formato.

La scelta riguarda la prima versione. Il filesystem definitivo e la strategia di aggiornamento A/B restano decisioni aperte.

## Alternative

Esame del 26 dicembre 2026, sul codice pubblicato su crates.io.

| Candidato | Implementazione Rust | Licenza | Valutazione |
|---|---|---|---|
| **ext4, `rsext4` 0.9.2** | Lettura e scrittura con registro delle modifiche, senza libreria standard, 11 punti `unsafe` | Apache-2.0 | **Scelto** |
| ext4, `ext4plus` 0.1.0-rc.2 | Scrittura senza registro: gli autori segnalano difetti noti e consigliano di scrivere solo su dischi temporanei | MIT o Apache-2.0 | Non resiste alle interruzioni |
| ext4, `rust-fs-ext4` 0.10.0 | Completa e molto provata dagli autori, ma richiede la libreria standard | MIT | Da riesaminare quando NOVA avrà `std` |
| Btrfs, `btrfs-fs` e `btrfs-transaction` 0.13.0 | Sola lettura la prima, sperimentale la seconda; entrambe con libreria standard | MIT o Apache-2.0 | Formato più ricco, implementazione non pronta |
| RedoxFS 0.9.1 | Completa, con checksum dei dati e cifratura, circa 170 punti `unsafe` | MIT | Usata quasi solo da Redox: mancano strumenti indipendenti di controllo e recupero |
| ZFS | Nessuna implementazione Rust esaminata | CDDL | Licenza e dimensioni, già indicate come dubbi dalla specifica |

## Decisione

ext4 tramite `rsext4`, dietro l'interfaccia comune `nova-vfs`.

- **Prove proprie prima della scelta:** 1220 spegnimenti simulati senza perdite, con controllo di `e2fsck`. Una parte resta nel repository come prova automatica.
- **Un difetto trovato e corretto**, nel conteggio dei blocchi delle cartelle: vedere [`third_party`](../../third_party/README.md).
- **Strumenti maturi:** da Linux si possono leggere, controllare e riparare i dischi di NOVA.

## Requisiti della specifica

| Requisito (cap. 12.1) | Con ext4 |
|---|---|
| Registro delle modifiche e recupero | Sì, provati |
| Checksum | Solo per le strutture del filesystem, non per i dati |
| Controllo e riparazione | Con `e2fsck`, da Linux |
| File piccoli e grandi | Sì |
| Permessi | Decisi da NOVA, non dai campi di ext4 |
| Crittografia, TRIM, quote | Da aggiungere |
| Snapshot e compressione | **No** |

## Conseguenze

- Gli snapshot, utili agli aggiornamenti atomici, richiederanno un livello sotto il filesystem o un altro filesystem. L'interfaccia comune permette entrambe le strade.
- `rsext4` è giovane e cambia spesso: la versione è bloccata e ogni aggiornamento ripete le prove.
- Il filesystem funzionerà in un programma isolato: un suo errore non fermerà il kernel.

## Verifica

`cargo test --package nova-filesystem`. Descrizione in [Filesystem](../storage/filesystem.md).
