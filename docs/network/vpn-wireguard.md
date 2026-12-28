# VPN WireGuard

**Il sistema sa usare una VPN, ma l'utente non ha ancora modo di attivarla.** Mancano la conservazione delle chiavi con le conferme e la finestra. I motivi delle scelte sono nelle decisioni [0197](../decisions/0197-protocollo-wireguard.md) e [0198](../decisions/0198-servizio-vpn.md).

| Componente | Compito |
|---|---|
| `nova-wireguard` | Protocollo e lettura delle configurazioni |
| `nova-vpn-service` | Custodisce la configurazione, cifra e parla con il server |
| `nova-vpn-protocol`, `nova-vpn-client` | Richieste al servizio, per la sessione |
| [Servizio di rete](servizio-di-rete.md) | Decide che cosa passa dalla VPN e ferma il resto |

## Collegamento

1. Chi lo usa consegna il testo della configurazione. **Non parte nessun messaggio.**
2. `connect` cerca l'indirizzo del server, se è un nome, con la rete normale.
3. Il servizio di rete affida il traffico alla VPN. Da qui in poi ciò che è diretto alle reti della configurazione non passa altrove, neanche se il server non ha ancora risposto.
4. `disconnect` chiude, azzera le chiavi e riapre la rete. Lo fa anche la fine della sessione.

Nessun collegamento parte da solo, nemmeno all'avvio del computer.

| Fase | Significato | Traffico della VPN |
|---|---|---|
| `Empty`, `Ready` | Nessuna configurazione, oppure pronta | Rete normale |
| `Searching` | Cerca l'indirizzo del server | Rete normale |
| `Connecting` | Attende la prima risposta | Fermo |
| `Connected` | In uso | Cifrato |
| `Silent` | Il server non risponde da 10 secondi, o la rete riparte. Continua a provare | Fermo |
| `Blocked` | Il servizio si è interrotto e ha perso la configurazione | Fermo, finché l'utente non si scollega |

Un server spento si nota quando il computer gli invia qualcosa: fino a circa 25 secondi dopo.

## Che cosa passa dalla VPN

- Se la configurazione riguarda tutto il traffico IPv4 o IPv6, **tutto si ferma o passa dalla VPN**, anche l'altra versione e i dispositivi di casa. Restano sul cavo solo i messaggi cifrati e quelli che tengono in piedi la rete: DHCP, ARP e ricerca dei vicini.
- Se riguarda solo alcune reti, il resto usa la rete normale.
- I nomi si chiedono ai server indicati nella configurazione, attraverso la VPN.
- Le connessioni già aperte che dovrebbero passare dalla VPN si chiudono.
- Permessi e firewall valgono come prima.
- Il controllo si ripete su ogni pacchetto prima che arrivi alla scheda: un errore nella scelta della strada lo ferma, non lo fa uscire.

## Protocollo

```rust
let configuration = Configuration::parse(&file)?;
let mut tunnel = Tunnel::new(&configuration)?;   // nessun messaggio
let request = tunnel.connect();                  // da inviare al server
let received = tunnel.receive(source, message);  // risposte da inviare e pacchetto arrivato
```

`Tunnel` non apre connessioni: riceve e restituisce messaggi, e chi lo usa decide se trasmetterli. Prima di `connect` non ne produce, neanche se la configurazione prevede messaggi periodici o se qualcuno gli scrive.

## File di configurazione

Si legge il formato di `wg-quick`, quello che danno i fornitori di VPN.

| Sezione | Voci |
|---|---|
| `[Interface]` | `PrivateKey`, `Address`, `DNS`, `MTU`, `ListenPort` |
| `[Peer]`, una sola | `PublicKey`, `PresharedKey`, `AllowedIPs`, `Endpoint`, `PersistentKeepalive` |

- Servono `PrivateKey`, `Address`, `PublicKey`, `AllowedIPs` ed `Endpoint`.
- `PreUp`, `PostUp`, `PreDown`, `PostDown`, `SaveConfig`, `Table`, `FwMark` e i domini in `DNS` **non hanno effetto**: `Configuration::ignored` li elenca, con la riga, per mostrarli prima di accettare il file. Nessun comando viene eseguito.
- Ogni altra voce è un errore. Gli errori indicano la riga, mai il contenuto.
- `Configuration::carries_everything` dice se nella VPN passa tutto il traffico IPv4 o IPv6.

## Chiavi

- La chiave segreta e quella aggiuntiva si azzerano quando non servono più e non compaiono nei messaggi di errore o di diagnosi. Il testo del file, che le contiene, lo deve azzerare chi lo ha letto.
- La lettura delle chiavi dura lo stesso tempo qualunque sia il loro contenuto.
- Quelle temporanee si rinnovano ogni due minuti durante l'uso. Senza traffico scadono, e il pacchetto successivo ne chiede di nuove.

## Pacchetti

- Escono solo verso le reti in `AllowedIPs` ed entrano solo da quelle: il server non può fingere un altro mittente.
- Prima della risposta del server se ne conservano al massimo 256.
- I messaggi falsi, alterati o ripetuti si ignorano, senza risposta.
- Se il server non risponde per un minuto e mezzo, `tick` lo segnala una volta e i tentativi finiscono.

## Prove

- **Libreria originale, con la cifratura sostituita:** le sue 31 prove, i dati di RFC 8439 e ogni byte alterato. Si eseguono a mano, quando si aggiorna: `cargo test` in una copia della cartella.
- **Su Linux:** 9 prove sui file e 10 sul collegamento, con un orologio comandato: rinnovo delle chiavi, server che non risponde o sparisce, chiavi sbagliate, messaggi alterati e ripetuti.
- **Con `wireguard-go`,** un'implementazione indipendente, in una rete isolata: i due lati si collegano, chiunque inizi, con la chiave aggiuntiva. A mano: `cargo test --package nova-wireguard --test wireguard_go -- --ignored`.
- **Dati alterati:** `cargo nova fuzz vpn-configurazione vpn-messaggi vpn-pacchetti`. L'ultimo controlla anche che nulla esca dalla VPN.
- **Instradamento, su Linux:** 7 prove in `nova-net-stack` con due computer e un cavo da cui si legge tutto.
- **In QEMU,** scenario `vpn`, con un server simulato che conta i pacchetti visibili sul cavo; nessuno deve esserlo:
  - TCP, UDP, nomi, IPv4 e IPv6 con tutto il traffico nella VPN, poi con due sole reti;
  - chiave sbagliata, nome del server inesistente, server che tace 40 secondi, cavo scollegato;
  - servizio della VPN interrotto: traffico fermo finché non ci si scollega; servizio di rete interrotto: la VPN riprende;
  - velocità, contando i dati nelle due direzioni: 12 Mbit/s con la VPN e 27 senza, in una macchina simulata.
- **In QEMU,** scenario `permessi`: scambio delle chiavi e 2000 pacchetti dentro un'applicazione, con la velocità nel registro: 37 Mbit/s nella macchina virtuale simulata, che non dice nulla di un computer vero.

## Limiti

- Niente segreti conservati, conferme o finestra: sono le tappe successive. Per ora la configurazione resta solo in memoria.
- Se l'orologio torna indietro il server può rifiutare il collegamento.
- La velocità su un computer vero non è stata misurata.
- Un solo server per configurazione.
- L'accordo sulla chiave non resiste ai futuri computer quantistici, se non si usa anche `PresharedKey`.
- La libreria non ha ancora avuto una revisione esterna in questa forma.
- Mai provato con un fornitore di VPN.
