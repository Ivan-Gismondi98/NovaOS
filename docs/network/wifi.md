# Wi-Fi

**In costruzione:** NOVA OS si collega a un router Linux in QEMU, con una scheda simulata. Mancano le finestre per scegliere la rete e il driver di una scheda vera. I motivi delle scelte sono nelle decisioni [0293](../decisions/0293-wifi-wpa2.md), [0294](../decisions/0294-servizio-wifi.md) e [0279](../decisions/0279-wifi-wpa3.md).

## Reti ammesse

| Rete | Collegamento |
|---|---|
| WPA2 con password | Sì, con cifratura AES (CCMP) |
| WPA3 con password | Sì |
| WPA2 e WPA3 insieme | Sì, come WPA3 |
| Aperta | Sì, ma solo se richiesto in modo esplicito |
| WEP, primo WPA, o WPA2 insieme a TKIP | No: cifrature superate |
| Aziendale, con nome utente | No |

Un router impostato su «WPA/WPA2 misto» di solito usa TKIP per i messaggi diretti a tutti. NOVA OS lo rifiuta: va impostato su «solo WPA2», «WPA2/WPA3» o «solo WPA3».

## Programmi

| Programma | Compito | Non vede |
|---|---|---|
| Driver della radio | Trasmette, riceve e cambia canale, con il protocollo di `drivers/nova-radio` | Password e chiavi |
| Servizio `wifi`, `network/nova-wifi-service` | Cerca le reti, si collega e cifra | Connessioni dei programmi |
| [Servizio di rete](servizio-di-rete.md) | Usa il Wi-Fi come una scheda con il cavo | Password e radio |

Il servizio di rete usa il cavo quando è collegato, altrimenti il Wi-Fi. Nel passaggio l'indirizzo cambia e le connessioni aperte si chiudono.

## Scelta della rete

La sessione di un utente riceve un canale verso il servizio; un ospite no, e nemmeno le applicazioni. Si usa con `network/nova-wifi-client`:

| Richiesta | Risposta |
|---|---|
| `search` | Subito. La ricerca è finita quando cambia il numero in `state` |
| `networks` | Reti vicine, ognuna una sola volta: nome, segnale e protezione |
| `connect` | Subito. Senza password la rete deve essere aperta |
| `disconnect` | La rete e la password sono dimenticate |
| `state` | Che cosa sta facendo, perché l'ultimo collegamento non è riuscito, segnale e rete scelta |

- Se la rete scompare il servizio la cerca da solo e si ricollega, anche dopo che la sessione è finita.
- La password resta solo nella memoria del servizio: allo spegnimento si perde. Nessuna risposta la contiene.
- Il [registro delle operazioni](../services/registro-delle-operazioni.md) riceve chi ha scelto una rete e con quale esito, non quale rete.

## Uso della libreria

`Wireless` sceglie il canale, cerca le reti, ne tiene l'elenco e si ricollega. Per un solo collegamento bastano `Scan` e `Station`:

```rust
let mut scan = Scan::new();
scan.receive(&message, reception);          // ogni messaggio ricevuto durante la ricerca
let network = &scan.networks()[0];          // dal segnale più forte

let passphrase = Passphrase::new("…", &ssid)?;
let mut station = Station::new(address);
station.connect(network, &ssid, &Credentials::Passphrase(passphrase), random, now)?;
```

Nessuna delle tre usa la radio o legge l'orologio. Chi usa `Station`:

- trasmette ciò che restituisce `transmit`, dopo ogni altra chiamata;
- consegna a `receive` ogni messaggio ricevuto, senza la somma di controllo finale, e ne ottiene pacchetti Ethernet;
- chiama `tick` almeno dieci volte al secondo;
- fornisce 32 byte casuali diversi per ogni collegamento.

| Stato | Significato |
|---|---|
| `Joining` | La rete non ha ancora accettato il computer |
| `Securing` | Si concordano le chiavi; nessun dato passa |
| `Connected` | I pacchetti passano |
| `Failed` | Con il motivo: silenzio, password sbagliata, rifiuto, chiusura, annunci alterati |

Una rete WPA2 non dice che la password è sbagliata: lo si deduce quando smette di rispondere, o chiude, dopo aver ricevuto la prima firma. Con WPA3 lo si sa subito.

## Sicurezza

- **Password:** si unisce subito al nome della rete. Il risultato vale solo per quella rete, si azzera quando non serve e non compare nei messaggi di errore.
- **Rete con lo stesso nome:** una rete aperta non può prendere il posto di quella protetta, perché chi si collega indica anche la protezione attesa.
- **Da WPA3 a WPA2:** se tra i router con quel nome uno offre WPA3, quelli con il solo WPA2 sono ignorati finché non si sceglie di nuovo la rete.
- **Falsa chiusura:** con WPA3, e con WPA2 se la rete lo permette, una chiusura non cifrata non vale. Il computer chiede alla rete se è vera: se risponde si continua, altrimenti dopo un secondo il collegamento si chiude.
- **Annunci alterati:** la protezione annunciata si confronta con quella firmata durante l'accordo sulle chiavi. Se è diversa, il collegamento si chiude.
- **Messaggi ripetuti:** ogni numero vale una volta. Una richiesta ripetuta non rimette in uso le stesse chiavi, come sfruttava l'attacco KRACK del 2017.
- **Messaggi divisi o raggruppati:** rifiutati. Sono la base degli attacchi FragAttacks del 2021.
- **Chiave comune:** chi è nella stessa rete la conosce. Con quella si accettano solo messaggi diretti a tutti, mai a un solo computer.

## Limiti attuali

- Se una rete WPA2 non protegge i messaggi di controllo, un estraneo può interrompere il collegamento con una falsa chiusura.
- WPA3 usa la sola curva P-256, quella che ogni router deve avere. La libreria che la calcola, `p256`, non è mai stata esaminata da esperti indipendenti.
- Con una chiave di 64 cifre esadecimali al posto della password si usa WPA2: WPA3 richiede la password.
- La cifratura usa il processore, non la scheda.
- Solo le velocità di base, fino a 54 Mbit/s, e nessuna priorità.
- Se la rete rinnova la chiave principale, il collegamento si chiude e va ripetuto. Quella comune invece si rinnova.
- Se la rete cambia canale il collegamento si interrompe finché una ricerca non la ritrova.
- Una rete nascosta si vede senza nome, e non ci si può collegare.
- Le password non si conservano: dopo ogni accensione la rete va scelta di nuovo.

## Prove

Su Linux, con `cargo test -p nova-wifi`:

- password, chiavi e cifratura confrontate con i valori pubblicati nella norma 802.11, allegato J, anche per lo scambio di WPA3;
- un router simulato, che usa le librerie di cifratura senza passare dal codice della libreria, per collegamento, dati e casi di errore o attacco descritti sopra;
- ricerca su tutti i canali, scelta tra più router con lo stesso nome, ritorno alla rete;
- [dati alterati](../development/prove-con-dati-alterati.md): `wifi-reti`, `wifi-collegamento` e `wifi-wpa3`.

In QEMU, scenario `wifi`, con un router in un'altra macchina virtuale, su cui girano Linux 6.8 e `hostapd` 2.10:

- ricerca di quattro reti: una WPA2, una aperta e due WPA3, che usano la password in modi diversi;
- password sbagliata, password per la rete aperta e rete assente: rifiutate con il motivo giusto;
- collegamento, indirizzo assegnato dal router e connessione TCP, che continua durante un'altra ricerca;
- un milione di byte in andata e ritorno;
- router spento per tre secondi: il computer si ricollega da solo e la stessa connessione riprende;
- cavo collegato e poi scollegato: si passa dal cavo e si torna al Wi-Fi, rimasto collegato;
- rete lasciata: il router non si raggiunge più;
- su ciascuna rete WPA3: password sbagliata, collegamento e connessione TCP, che continua dopo una falsa chiusura inviata da un estraneo.

`cargo nova` porta i messaggi da una macchina all'altra e li legge tutti: la prova fallisce se le password o il testo inviato passano in chiaro, se quelli cifrati sono troppo pochi, o se il computer non verifica le false chiusure.

La scheda è una Ethernet di QEMU che trasporta messaggi Wi-Fi: non prova radio, distanza, disturbi e velocità. Nessuna scheda e nessun router veri sono stati ancora usati. La prima volta la prova scarica circa 150 MB di [pacchetti di Ubuntu](../../LICENSES/README.md#router-per-la-prova-del-wi-fi).
