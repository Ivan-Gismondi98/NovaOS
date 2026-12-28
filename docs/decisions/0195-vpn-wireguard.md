# 0195 — WireGuard come protocollo VPN iniziale

- **Stato:** Approvata, realizzata in parte
- **Data:** 27 dicembre 2026
- **Approvata da:** Il Señor, responsabile del progetto
- **Riferimenti:** roadmap, Fase 10; [Servizio di rete](../network/servizio-di-rete.md)

## Contesto

La VPN manca, e il protocollo era una scelta aperta.

## Decisione

1. Il primo protocollo VPN di NOVA OS è WireGuard.
2. Si usano implementazioni e librerie mature e verificate, senza scrivere algoritmi crittografici propri.
3. Le chiavi si gestiscono in modo sicuro.
4. Nessuna trasmissione avviene senza il consenso dell'utente.

## Conseguenze

- La libreria è scelta nella decisione [0197](0197-protocollo-wireguard.md).
- Nessun servizio VPN è compreso o consigliato: l'utente indica il proprio.
- Il piano, in quattro tappe, è approvato dal responsabile del progetto il 27 dicembre 2026.
