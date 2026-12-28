# VPN WireGuard

**Il sistema non si collega ancora a una VPN.** Sono pronti il protocollo e la lettura delle configurazioni, in `network/nova-wireguard`. Mancano il servizio, la conservazione delle chiavi con le conferme e la finestra. I motivi delle scelte sono nella decisione [0197](../decisions/0197-protocollo-wireguard.md).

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
- **Dati alterati:** `cargo nova fuzz vpn-configurazione vpn-messaggi`.
- **In QEMU,** scenario `permessi`: scambio delle chiavi e 2000 pacchetti dentro un'applicazione, con la velocità nel registro: 37 Mbit/s nella macchina virtuale simulata, che non dice nulla di un computer vero.

## Limiti

- Niente traffico vero, segreti conservati, conferme o finestra: sono le tappe successive.
- Un solo server per configurazione.
- L'accordo sulla chiave non resiste ai futuri computer quantistici, se non si usa anche `PresharedKey`.
- La libreria non ha ancora avuto una revisione esterna in questa forma.
- Mai provato con un fornitore di VPN.
