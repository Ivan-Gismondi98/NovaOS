# 0060 — Formato dei pacchetti

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 14 e 36; roadmap, Fase 14; decisione [0030](0030-permessi.md)

## Contesto

La specifica chiede un formato nativo firmato, con manifesto, impronte, dipendenze e permessi. L'estensione `.nova` è provvisoria.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Contenitore | **Formato proprio, molto semplice** | Un solo modo di scrivere ogni pacchetto e poche righe da verificare |
| | ZIP o tar | Strumenti già pronti, ma con percorsi ambigui, duplicati e collegamenti da vietare uno per uno |
| Ciò che si firma | **Manifesto ed elenco con le impronte** | La firma si controlla prima di leggere il resto, e un pacchetto grande occupa poca memoria |
| | Tutto il file | Più semplice, ma andrebbe letto due volte |
| Firma | **Ed25519 con `ed25519-dalek`** | Chiavi brevi, nessun parametro da sbagliare, libreria diffusa |
| | `ed25519-compact` | Nessuna dipendenza, ma è meno usata |
| | Resistente ai computer quantistici (ML-DSA) | Firme molto più grandi e librerie recenti: il numero di versione del formato permetterà di aggiungerla |
| Impronte | **SHA-256** | Standard, con istruzioni dedicate nei processori |
| Comandi durante l'installazione | **Nessuno** | Un pacchetto non può agire prima che l'utente avvii l'applicazione |
| Manifesto | **Righe `chiave = valore`, come i servizi** | Un solo stile di lettura in tutto il sistema |
| Compressione | **Rimandata** | Va scelta con misure reali |

## Decisione

Come descritto in [Pacchetti](../apps/pacchetti.md). Formato ed estensione restano provvisori fino alla prima versione pubblica.

## Conseguenze

- La chiave identifica chi pubblica. Un aggiornamento dovrà avere la stessa chiave della versione installata.
- Servirà un modo per sostituire e revocare le chiavi prima di una distribuzione pubblica. La sostituzione è nella [decisione 0118](0118-cambio-di-chiave.md).
- Il manifesto delle applicazioni installate ora richiede identificativo, nome, versione ed editore.
- Nuove dipendenze con licenza BSD-3-Clause, che chiede di riportarne il testo in ciò che si distribuisce.

## Verifica

Prove di `applications/nova-app-manifest`, `applications/nova-package` e `tools/nova-dev`; `cargo nova run --scenario permessi`.
