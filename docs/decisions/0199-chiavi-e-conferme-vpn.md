# 0199 — Chiavi della VPN e conferma dell'amministratore

- **Stato:** Approvata; i dettagli indicati sotto sono scelti per delega, da rivedere. Collegarsi ed eliminare la propria VPN senza essere amministratore è confermato da Il Señor il 28 dicembre 2026
- **Data:** 27 dicembre 2026
- **Approvata da:** Il Señor, responsabile del progetto, con il piano della VPN
- **Riferimenti:** decisioni [0031](0031-segreti.md), [0195](0195-vpn-wireguard.md) e [0198](0198-servizio-vpn.md); [VPN WireGuard](../network/vpn-wireguard.md)

## Contesto

Il piano approvato chiede chiavi cifrate nel servizio dei segreti, mai visibili in finestre, registri o errori; un riassunto da mostrare prima di accettare un file; la conferma di un amministratore con la password; un registro di collegamenti e scollegamenti senza chiavi né siti. È la terza delle quattro tappe.

## Decisione

1. Il servizio della VPN legge il file, azzera la memoria con cui lo ha ricevuto e restituisce un riassunto senza chiavi: server, indirizzi, reti, servizi dei nomi, messaggi periodici e voci ignorate.
2. La configurazione si conserva solo con un biglietto del servizio di identità, che lo dà a un amministratore dopo la password e che vale una volta, per la sola VPN.
3. La conferma vale solo per il canale che ha mostrato il riassunto. Un altro programma non può sostituire il file tra il riassunto e la password.
4. Le configurazioni stanno tra i segreti dell'utente, in uno spazio che solo il servizio della VPN raggiunge. Nemmeno la sessione può leggerle. Alla fine della sessione si chiudono con gli altri segreti.
5. Il registro delle operazioni riceve chi ha aggiunto, eliminato, collegato e scollegato una VPN. Non riceve nomi, server o indirizzi.

## Scelte per delega

| Tema | Scelta | Motivo |
|---|---|---|
| A chi appartiene una VPN | All'utente che l'ha aggiunta | I segreti sono cifrati con la sua password. Una VPN per tutti richiederebbe chiavi leggibili senza nessuno al computer |
| Collegarsi, scollegarsi, eliminare | Senza password | L'amministratore ha già accettato quella configurazione; le altre due operazioni non inviano dati |
| Servizio interrotto | Riceve di nuovo i segreti, ma il traffico resta fermo finché l'utente non decide | Nulla si collega da solo |
| Nuovo collegamento dopo un'interruzione | Usa l'ultimo indirizzo conosciuto del server | Con il traffico fermo non si può chiedere il nome a nessuno senza uscire dalla VPN |
| Orologio riportato indietro | L'ora inviata al server non precede mai l'ultima usata, conservata tra i segreti | Il server rifiuta le richieste meno recenti |
| Commenti del file | Non si conservano | Possono contenere dati personali e non servono |

## Conseguenze

- `gotatun-noise` ha una modifica in più, che riguarda solo l'ora della richiesta.
- Lo spazio è quello di un'applicazione: circa 23 KB per utente, di solito trenta VPN. Un elenco di reti molto lungo può non entrarci.
- Chi ricomincia da capo con i segreti, perché un amministratore gli ha sostituito la password, deve importare di nuovo le VPN.
- Il file originale resta dov'era: proporre di eliminarlo spetta alla finestra.

## Verifica

Vedere [Prove](../network/vpn-wireguard.md#prove).
