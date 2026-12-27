# 0195 — WireGuard come protocollo VPN iniziale

- **Stato:** Approvata, non ancora realizzata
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

- La libreria va ancora scelta: il piano ne confronterà provenienza, licenza, manutenzione e verifiche ricevute.
- Nessun servizio VPN è compreso o consigliato: l'utente indica il proprio.
- La realizzazione richiede un piano approvato dal responsabile del progetto.
