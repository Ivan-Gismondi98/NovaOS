# 0068 — File e processi dei programmi Linux

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** REV16, cap. 4 (Fase 14B); decisione [0067](0067-programmi-linux.md)

## Contesto

Un programma per Linux si aspetta un solo albero di file, permessi per ogni file e `fork`, che copia il processo. NOVA OS concede cartelle, decide i permessi nel servizio dei file e avvia programmi senza copiarne altri.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| File | **Solo le cartelle concesse, nei percorsi scelti da chi avvia il programma** | Stesse regole dei programmi di NOVA OS. Fuori da lì non esiste nulla |
| | Un disco con un sistema Linux | Servirà forse ai pacchetti Linux: si può aggiungere come cartella concessa |
| Permessi e date | **Valori fissi in lettura, modifiche accettate senza effetto** | Molti programmi si fermerebbero per un errore. Le regole vere restano quelle del servizio dei file |
| | Errore a ogni modifica | Più esplicito, ma impedisce anche una semplice copia |
| Memoria di un file | **Copia privata; errore per le modifiche condivise** | Un errore è meglio di dati che non arrivano al disco |
| Nuovi processi | **`vfork` seguito da `execve`, con lo stesso thread nella parte del nuovo processo** | È ciò che fanno le librerie C per avviare un programma, senza copiare memoria |
| | `fork` completo | Serve alle shell: richiede di copiare la memoria in un altro processo. Rimandato |
| File aperti passati a un altro programma | **Riaperti nella stessa posizione** | Non serve un nuovo servizio. La posizione poi non è più in comune |

## Conseguenze

- Ogni programma avviato è un processo di NOVA OS con le stesse cartelle, mai di più, e con risorse sottratte a chi lo avvia.
- Una shell per Linux usa `fork`: vedere la decisione [0071](0071-copia-dei-processi-linux.md).
- Chi avvia un programma Linux deve rendere leggibile il file del traduttore, altrimenti quel programma non può avviarne altri.

## Verifica

`cargo nova run --scenario linux`. Il funzionamento è in [Programmi per Linux](../compat/programmi-linux.md).
