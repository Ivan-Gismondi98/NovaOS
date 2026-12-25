# 0001 — Roadmap a Fasi

- **Stato:** Approvata
- **Data:** 2026-12-26
- **Approvata da:** responsabile del progetto
- **Riferimenti:** specifica, cap. 29; REV4, cap. 42; DO, cap. 6; questione A-02

## Contesto

La specifica contiene due roadmap: le Milestone 0-14 e le Fasi 0-19. Non coincidono: la Milestone 1 avvia un kernel minimo, la Fase 1 un programma UEFI.

## Alternative

- **Fasi 0-19:** più recenti e dettagliate, con passi iniziali più piccoli. Alcune aree non sono ancora assegnate a una fase (C-05).
- **Milestone 0-14:** portano prima al kernel, ma uniscono nello stesso passo programma UEFI, protocollo di avvio e kernel.

## Decisione

Si seguono le Fasi 0-19. Le Milestone restano nella specifica come riferimento per attività e criteri.

## Conseguenze

- Il contenuto della Milestone 1 si distribuisce tra la Fase 1 (programma UEFI) e la Fase 2 (protocollo di avvio e kernel minimo).
- Prima di aprire una fase si controllano anche i criteri delle Milestone corrispondenti, per non perdere requisiti.
- La scelta è reversibile e non modifica la specifica. Andrà riportata nella prossima revisione utile.

## Verifica

README e registro indicano sempre la Fase in corso.
