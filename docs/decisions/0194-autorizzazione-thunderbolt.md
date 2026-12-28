# 0194 — Autorizzazione delle periferiche Thunderbolt

- **Stato:** Approvata, realizzata in parte con la decisione [0220](0220-schede-in-attesa.md)
- **Data:** 27 dicembre 2026
- **Approvata da:** Il Señor, responsabile del progetto
- **Riferimenti:** decisioni [0185](0185-schede-a-computer-acceso.md), [0190](0190-rete-a-computer-acceso.md) e [0191](0191-dischi-a-computer-acceso.md)

## Contesto

Una periferica Thunderbolt si presenta al sistema come una scheda interna. Oggi una scheda che arriva a computer acceso si usa subito, senza chiedere: il sistema non distingue un alloggiamento interno da una presa esterna.

## Decisione

1. Una periferica Thunderbolt nuova si attiva solo dopo l'autorizzazione dell'utente.
2. L'autorizzazione si può revocare.

## Conseguenze

- Thunderbolt non è ancora gestito, e nessuna periferica di questo tipo è stata provata. L'autorizzazione dovrà esistere prima di dichiararlo supportato.
- Fino ad allora vale il comportamento attuale delle schede collegate a computer acceso. Dove il computer isola i dispositivi, vedono solo la memoria che ricevono.
- Restano da definire nel piano: come si riconosce una periferica già autorizzata, chi può autorizzarla e che cosa accade prima dell'accesso.
- La realizzazione richiede un piano approvato dal responsabile del progetto.
