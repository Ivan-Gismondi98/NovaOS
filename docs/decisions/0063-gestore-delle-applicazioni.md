# 0063 — Gestore delle applicazioni

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 36 e 40; roadmap, Fase 14; decisioni [0030](0030-permessi.md) e [0061](0061-installazione-dei-pacchetti.md)

## Contesto

La specifica approva un Application Manager in user-space, che non diventi un componente privilegiato. Resta da scegliere dove eseguirlo e che cosa controlla.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Dove si trova | **Nella sessione, sopra la scrivania** | Ha solo i diritti di quell'utente, e la scrivania ne ha meno di lui |
| | Servizio unico per tutti gli utenti | Un difetto coinvolgerebbe ogni sessione, e dovrebbe distinguere gli utenti |
| | Dentro la scrivania | Il programma più esposto avrebbe anche segreti, rete e permessi |
| Controllo all'avvio | **Firma, manifesto e programma** | Rileva i file alterati senza rileggere quelli grandi |
| | Tutti i file | Un'applicazione da 1 GiB impiegherebbe secondi per partire |
| | Nessuno | Un file alterato sul disco verrebbe eseguito |
| Applicazioni installate senza firma | **Non si avviano** | Il profilo standard spetta a ciò che un amministratore ha installato |
| Stato delle applicazioni | **Avvisi del gestore** | La scrivania non deve interrogarlo di continuo |

## Decisione

Come descritto in [Gestore delle applicazioni](../apps/gestore-delle-applicazioni.md).

## Conseguenze

- `programmi/scrivania` è il nome riservato al programma grafico della Fase 13.
- Le applicazioni ora leggono i propri file in `/applicazione` e quelli richiesti in `/richieste`.
- Le applicazioni scaricate e non installate restano possibili solo con `nova-launcher`, nel profilo ristretto.

## Verifica

Prove di `applications/nova-app-protocol` e `userland/nova-launcher`; `cargo nova run --scenario applicazioni` e `--scenario permessi`.
