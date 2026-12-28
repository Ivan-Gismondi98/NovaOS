# 0198 — Servizio della VPN e traffico fermo in caso di caduta

- **Stato:** Approvata; i dettagli indicati sotto sono scelti per delega, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Il Señor, responsabile del progetto, con il piano della VPN
- **Riferimenti:** decisioni [0195](0195-vpn-wireguard.md), [0197](0197-protocollo-wireguard.md) e [0035](0035-collocazione-della-rete.md); [VPN WireGuard](../network/vpn-wireguard.md)

## Contesto

Il piano approvato chiede un programma separato che cifri, il traffico affidato dal servizio di rete e il blocco se la VPN cade: nessun dato deve passare fuori di nascosto. È la seconda delle quattro tappe.

## Decisione

1. `nova-vpn-service` custodisce la configurazione, cifra e parla con il server. Non vede la scheda di rete, i file o le finestre. Il servizio di rete non riceve mai le chiavi.
2. Il servizio di rete decide che cosa passa dalla VPN, e lo controlla di nuovo su ogni pacchetto che sta per uscire dalla scheda. Il blocco è attivo prima del primo messaggio al server e finisce solo quando l'utente si scollega.
3. Il blocco resta valido anche se il server tace o se uno dei due servizi si interrompe. Per questo il servizio di rete scrive reti e indirizzi, senza chiavi, in un file della propria cartella, eliminato alla disconnessione e a ogni avvio del computer.
4. Solo il servizio della VPN può affidare il traffico: lo garantisce il gestore dei servizi, che indica al servizio di rete chi si collega.

## Scelte per delega

| Tema | Scelta | Motivo |
|---|---|---|
| Connessioni già aperte | Si chiudono, se il loro traffico deve passare dalla VPN | Continuerebbero fuori, con l'indirizzo vero |
| Dispositivi di casa, con tutto il traffico nella VPN | Non raggiungibili | Senza eccezioni nascoste; chi le vuole indica reti precise nella configurazione |
| Servizio della VPN interrotto | Chiavi e configurazione si perdono, il traffico resta fermo, l'utente decide | Conservare le chiavi altrove, prima dei segreti cifrati, sarebbe meno sicuro |
| Servizio di rete interrotto | La VPN riprende da sola | L'utente l'aveva chiesta e non l'ha conclusa |
| Fine della sessione | La VPN si chiude | La configurazione non deve restare a chi entra dopo |
| Ospite | Senza VPN | La configurazione è di chi amministra il computer |
| Memoria | Il servizio parte solo quando serve | Chi non usa una VPN non la paga |

## Conseguenze

- `smoltcp` ha una modifica in più, da riportare nelle versioni nuove.
- Il servizio di rete riceve una cartella propria. Senza, la VPN non parte.
- Se il servizio della VPN si interrompe cinque volte di seguito il sistema non lo riavvia più. La rete resta ferma fino al riavvio del computer.
- Per ora qualunque programma della sessione che riceve l'accesso può preparare una configurazione: la conferma con la password arriva con la terza tappa, e fino ad allora nessuna applicazione lo riceve.
- La richiesta contiene l'ora. Se l'orologio torna indietro il server può rifiutarla: lo gestirà la terza tappa, che può conservare l'ora dell'ultima.

## Verifica

Vedere [Prove](../network/vpn-wireguard.md#prove).
