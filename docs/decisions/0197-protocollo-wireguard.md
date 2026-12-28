# 0197 — Libreria e protocollo per la VPN

- **Stato:** Approvata; i dettagli indicati sotto sono scelti per delega, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Il Señor, responsabile del progetto, con il piano della VPN
- **Riferimenti:** decisioni [0195](0195-vpn-wireguard.md) e [0127](0127-connessioni-cifrate.md); [VPN WireGuard](../network/vpn-wireguard.md)

## Contesto

La decisione 0195 chiede una libreria matura, in Rust, e chiavi gestite in modo sicuro. Il piano approvato divide il lavoro in quattro tappe: questa è la prima, il protocollo.

## Decisione

1. Lo scambio delle chiavi è di `gotatun-noise`, di Mullvad, derivata da BoringTun di Cloudflare.
2. La cifratura è quella che il sistema usa già, `chacha20poly1305` di RustCrypto, al posto di `ring` e `aws-lc-rs`, che contengono C e assembly. Un modulo di circa cento righe riproduce la parte dell'interfaccia di `ring` che serve. Non contiene algoritmi, ma va incluso nella revisione di sicurezza esterna.
3. `nova-wireguard` legge la configurazione, controlla mittenti e destinatari e non apre connessioni: spetterà al servizio VPN, la seconda tappa.

## Scelte per delega

| Tema | Scelta | Motivo |
|---|---|---|
| Voci sconosciute nel file | Errore, con la riga | Ignorarle potrebbe togliere una protezione senza dirlo |
| Comandi nel file (`PostUp` e simili) | Mai eseguiti, elencati all'utente | Un file scaricato non deve poter avviare programmi |
| Server per configurazione | Uno | Basta per usare una VPN; più server servono a chi ne gestisce una |
| Chiavi pubbliche che renderebbero prevedibile il segreto | Rifiutate | Nessun server legittimo ne usa |
| Tutto il traffico | Riconosciuto anche se diviso in più reti, come `0.0.0.0/1` e `128.0.0.0/1` | È una forma diffusa, e in quel caso la rete va fermata se la VPN cade |
| Numeri casuali su NOVA OS | Quelli del processore, tramite il punto di collegamento previsto da `getrandom` | Se mancano, la VPN non si avvia |

## Conseguenze

- Due copie modificate in `third_party`, da aggiornare con le versioni nuove. La licenza MPL-2.0 richiede di rendere disponibile il loro sorgente a chi riceve NOVA OS.
- Un programma che usa `getrandom` su NOVA OS deve contenere anche `nova-wireguard`, oppure la compilazione si ferma. Se servirà ad altri, la funzione andrà spostata in una libreria a parte.
- WireGuard usa l'ora per riconoscere le richieste ripetute: se l'orologio torna indietro il server può rifiutare il collegamento finché non la raggiunge. Lo gestirà la seconda tappa.

## Verifica

Vedere [Prove](../network/vpn-wireguard.md#prove).
