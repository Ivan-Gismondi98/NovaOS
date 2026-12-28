# VPN WireGuard

Le VPN si aggiungono e si usano dalle [Impostazioni](../apps/impostazioni.md#vpn), e si accendono dai [Controlli rapidi](../apps/scrivania.md#controlli-rapidi). I motivi delle scelte sono nelle decisioni [0197](../decisions/0197-protocollo-wireguard.md), [0198](../decisions/0198-servizio-vpn.md), [0199](../decisions/0199-chiavi-e-conferme-vpn.md) e [0217](../decisions/0217-pagina-vpn.md).

| Componente | Compito |
|---|---|
| `nova-wireguard` | Protocollo e lettura delle configurazioni |
| `nova-vpn-service` | Custodisce le configurazioni, cifra e parla con il server |
| `nova-vpn-protocol`, `nova-vpn-client` | Richieste al servizio, per la sessione |
| [Servizio di rete](servizio-di-rete.md) | Decide che cosa passa dalla VPN e ferma il resto |

## Aggiungere una VPN

1. `prepare` consegna il testo del file. Il servizio lo legge, azzera la memoria con cui l'ha ricevuto e restituisce il riassunto da mostrare: server, indirizzi, reti o tutto il traffico, servizi dei nomi, messaggi periodici, voci ignorate. Mai le chiavi.
2. Un amministratore scrive la password. Il servizio di [identità](../services/identita.md) dà un biglietto, con `AuthorizeVpn`, che vale una volta e solo per questo.
3. `add` conserva la configurazione, con il nome scelto, tra i [segreti](../services/segreti.md) dell'utente. Vale quella mostrata dallo stesso canale, che nessun altro programma può sostituire.

**Non parte nessun messaggio.** `entry` elenca le VPN, `describe` ripete il riassunto, `remove` elimina anche le chiavi. Servono circa 23 KB in tutto: `Failure::Limit` se non bastano.

## Collegamento

1. `connect` indica la VPN. Una sola alla volta può essere in uso.
2. Il servizio cerca l'indirizzo del server, se è un nome, con la rete normale.
3. Il servizio di rete affida il traffico alla VPN. Da qui in poi ciò che è diretto alle reti della configurazione non passa altrove, neanche se il server non ha ancora risposto.
4. `disconnect` chiude, azzera le chiavi in memoria e riapre la rete. Lo fa anche la fine della sessione.

Nessun collegamento parte da solo, nemmeno all'avvio del computer.

| Fase | Significato | Traffico della VPN |
|---|---|---|
| `Idle` | Nessun collegamento | Rete normale |
| `Searching` | Cerca l'indirizzo del server | Rete normale |
| `Connecting` | Attende la prima risposta | Fermo |
| `Connected` | In uso | Cifrato |
| `Silent` | Il server non risponde da 10 secondi, o la rete riparte. Continua a provare | Fermo |
| `Blocked` | Il servizio si è interrotto | Fermo, finché l'utente non si scollega o si collega di nuovo |

Da `Blocked` un nuovo collegamento alla stessa VPN usa l'ultimo indirizzo del server: finché il traffico è fermo il suo nome non si può cercare. Per usarne un'altra, indicata da un nome, bisogna prima scollegarsi.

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

- Le configurazioni conservate stanno in uno spazio dei segreti che la sessione e le applicazioni non raggiungono. Se i segreti dell'utente non sono aperti, `Failure::Locked`.
- Il server rifiuta una richiesta meno recente dell'ultima. Il servizio conserva l'ora già usata e non ne invia una precedente, neanche se l'orologio torna indietro.

## Registro

Nel [registro delle operazioni](../services/registro-delle-operazioni.md) finiscono `vpn-aggiunta`, con il nome dell'amministratore, e `vpn-rimossa`, `vpn-collegata` e `vpn-scollegata`, con quello dell'utente. Una VPN chiusa senza che il server abbia mai risposto risulta `vpn-collegata`, fallita. Una conferma non valida risulta `amministrazione`, vietata. Nomi delle VPN, server e indirizzi non si registrano.

## Pacchetti

- Escono solo verso le reti in `AllowedIPs` ed entrano solo da quelle: il server non può fingere un altro mittente.
- Prima della risposta del server se ne conservano al massimo 256.
- I messaggi falsi, alterati o ripetuti si ignorano, senza risposta.
- Se il server non risponde per un minuto e mezzo, `tick` lo segnala una volta e i tentativi finiscono.

## Prove

- **Libreria originale, con la cifratura sostituita:** le sue 31 prove, i dati di RFC 8439 e ogni byte alterato. Si eseguono a mano, quando si aggiorna: `cargo test` in una copia della cartella.
- **Su Linux:** 9 prove sui file e 11 sul collegamento, con un orologio comandato: ora riportata indietro, rinnovo delle chiavi, server che non risponde o sparisce, chiavi sbagliate, messaggi alterati e ripetuti.
- **Con `wireguard-go`,** un'implementazione indipendente, in una rete isolata: i due lati si collegano, chiunque inizi, con la chiave aggiuntiva. A mano: `cargo test --package nova-wireguard --test wireguard_go -- --ignored`.
- **Dati alterati:** `cargo nova fuzz vpn-configurazione vpn-messaggi vpn-pacchetti`. L'ultimo controlla anche che nulla esca dalla VPN.
- **Instradamento, su Linux:** 7 prove in `nova-net-stack` con due computer e un cavo da cui si legge tutto.
- **In QEMU,** scenario `vpn`, con un server simulato che conta i pacchetti visibili sul cavo; nessuno deve esserlo:
  - TCP, UDP, nomi, IPv4 e IPv6 con tutto il traffico nella VPN, poi con due sole reti;
  - chiave sbagliata, nome del server inesistente, server che tace 40 secondi, cavo scollegato;
  - riassunto senza chiavi; biglietto inventato, già usato o per un'altra operazione; conferma da un altro canale; configurazione troppo lunga; segreti della VPN invisibili alla sessione;
  - orologio riportato indietro di un giorno;
  - servizio della VPN interrotto: traffico fermo finché non si decide; servizio di rete interrotto: la VPN riprende;
  - alla fine Linux controlla le operazioni registrate, e che non rivelino nome, server o indirizzi;
  - velocità, contando i dati nelle due direzioni: 12 Mbit/s con la VPN e 27 senza, in una macchina simulata.
- **In QEMU,** scenario `impostazioni-vpn`: la stessa VPN aggiunta, usata ed eliminata dalle finestre.
- **In QEMU,** scenario `permessi`: scambio delle chiavi e 2000 pacchetti dentro un'applicazione, con la velocità nel registro: 37 Mbit/s nella macchina virtuale simulata, che non dice nulla di un computer vero.

## Limiti

- La barra non mostra che una VPN è in uso: si vede aprendo i Controlli rapidi.
- Una VPN appartiene a un solo utente e si chiude con la sua sessione.
- La velocità su un computer vero non è stata misurata.
- Un solo server per configurazione.
- L'accordo sulla chiave non resiste ai futuri computer quantistici, se non si usa anche `PresharedKey`.
- La libreria non ha ancora avuto una revisione esterna in questa forma.
- Mai provato con un fornitore di VPN.
