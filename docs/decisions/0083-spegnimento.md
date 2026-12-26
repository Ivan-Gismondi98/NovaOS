# 0083 — Spegnimento del computer

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica ACPI, cap. 4.8, 7.4 e 16; decisioni [0006](0006-interrupt-e-tempo.md) e [0025](0025-programma-iniziale.md)

## Contesto

Il sistema chiudeva tutto e scriveva che si poteva spegnere il computer. Lo spegnimento richiede registri descritti dal firmware e due valori che stanno in una tabella scritta in un linguaggio proprio, AML.

## Alternative

| Alternativa | Motivo |
|---|---|
| **Cercare nella tabella il solo oggetto `_S5_`** | È costante e ha una forma fissa. Poche righe, senza eseguire codice del firmware nel kernel |
| Interprete AML completo | Servirà per batterie, sospensione e pulsanti, ma esegue codice del firmware: va progettato a parte, probabilmente fuori dal kernel |
| Funzione di spegnimento di UEFI | Richiede di conservare e mappare il codice del firmware nel kernel, che finora non lo esegue mai dopo l'avvio. Resta una possibile riserva |

## Decisione

Come descritto in [Spegnimento e riavvio](../kernel/alimentazione.md).

## Conseguenze

- Alcuni computer potrebbero non spegnersi: i dati sono comunque già salvati.
- Il programma di accesso spegne il computer terminando con successo, senza nuovi permessi o chiamate di sistema.

## Verifica

Prove di `kernel/nova-acpi`; `cargo nova run --scenario spegnimento`.
