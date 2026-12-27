# 0158 — Fuso orario di ogni utente

- **Stato:** Presa dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare. Il piano della Fase 13 lasciava il fuso orario fuori dalla tappa 13.5
- **Riferimenti:** specifica, Fase 13; aggiorna le decisioni [0101](0101-preferenze-dell-utente.md) e [0102](0102-barra-dock-e-ripartenza.md)

## Contesto

Il sistema mostrava l'ora UTC. Per un utente in Italia l'orologio era indietro di una o due ore, e l'aspetto automatico cambiava all'ora sbagliata.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Di chi è | Di ogni utente, con le altre preferenze | Cambiarlo non riguarda gli altri e non richiede un amministratore |
| Valore iniziale | Roma | Come lingua e tastiera |
| Che cosa si sceglie | Uno di 46 luoghi, con città e Paese in italiano | I circa 600 nomi IANA sono in inglese e molti sono doppioni |
| Regole | Libreria `jiff`, che contiene il database IANA | È in Rust e non richiede file sul disco |
| Chi le applica | Il servizio grafico, che manda alle finestre la sola differenza da UTC | Le regole stanno in un solo programma, e un'applicazione non conosce il luogo |
| Unità | Quarti d'ora | Bastano a ogni fuso orario di oggi |
| Cambio dell'ora legale | Il servizio ricontrolla a ogni quarto d'ora | I cambi avvengono sempre in un quarto d'ora esatto |
| Data nella barra | Giorno e mese in breve, solo se c'è spazio e se il computer la conosce | Con il testo grande l'ora conta di più |
| Orologio del computer | Contiene UTC | È la regola di Linux e delle macchine virtuali |

## Alternative

- **Un fuso orario per tutto il computer.** Più comune, ma servirebbe un permesso per cambiarlo.
- **Riconoscere il luogo dalla rete.** Manderebbe fuori un dato personale.
- **Scrivere il database a mano.** Le regole cambiano ogni anno: aggiornare una libreria è più sicuro.

## Conseguenze

- Un'applicazione con finestre può dedurre a grandi linee dove si trova l'utente, dalla differenza da UTC.
- Se un Paese cambia le proprie regole serve una nuova versione del sistema.
- Un computer con Windows di solito tiene l'ora locale nel proprio orologio: lì l'ora sarebbe sbagliata finché non si potrà scegliere.

## Verifica

Su Linux: regole di ogni luogo, i due cambi dell'ora in Italia, luoghi con mezz'ore e quarti d'ora, date vicine alla mezzanotte, testo al 200%. In QEMU, scenario `fuso-orario`.
