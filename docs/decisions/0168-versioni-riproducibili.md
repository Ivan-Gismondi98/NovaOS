# 0168 — Versioni riproducibili

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 24.3 e REV11, cap. 2

## Contesto

Chi riceve NOVA OS deve poter controllare che i file corrispondano al codice pubblicato: basta che chiunque, compilando lo stesso codice, ottenga gli stessi file. Finora cambiavano con la cartella, l'ora e un numero casuale. Contenevano anche i percorsi del computer di chi compila, compreso il suo nome utente.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Percorsi nei file | **Sostituiti con nomi fissi: `/nova`, `/cargo` e `/rust`** | Non rivelano nulla di chi compila |
| Cartella di compilazione | **La stessa per chi confronta, `/nova-src`** | Per i programmi con la libreria standard Cargo ricava i nomi interni anche dalla cartella |
| | Qualsiasi cartella | Servirebbe riunire tutti i programmi in un solo progetto Cargo |
| Date nei volumi | **Fisse, 1° gennaio 2026** | Una data vera non serve a chi usa il sistema |
| Confronto | **`cargo nova fingerprints`, che scrive le impronte SHA-256** | Due persone si scambiano poche righe invece dei file |

## Decisione

Come descritto in [Compilazione e prove](../development/build-e-test.md#versioni-riproducibili).

## Conseguenze

- Il programma UEFI che sceglie la versione da avviare non ha più i dati per il debugger.
- Nel debugger i sorgenti vanno indicati con `set substitute-path /nova <cartella>`.
- Restano diversi a ogni creazione i dischi pronti, come la chiavetta: contengono identificatori casuali, e la chiave che firma le applicazioni di prova.
- La toolchain è fissata in `rust-toolchain.toml`. mtools viene da Ubuntu e può cambiare con un aggiornamento.

## Verifica

Due copie separate del codice, compilate da zero sullo stesso computer, hanno dato 26 file identici: avvio, sistema, 23 programmi e servizio grafico. Manca il confronto tra due computer diversi.
