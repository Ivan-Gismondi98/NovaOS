# Wi-Fi

**In costruzione:** NOVA OS non si collega ancora a una rete Wi-Fi. Esiste la parte che non dipende dalla scheda, `network/nova-wifi`, provata su Linux. Mancano il servizio, le finestre e il driver di una scheda vera. I motivi delle scelte sono nella decisione [0293](../decisions/0293-wifi-wpa2.md).

## Reti ammesse

| Rete | Collegamento |
|---|---|
| WPA2 con password | Sì, con cifratura AES (CCMP) |
| WPA2 e WPA3 insieme | Sì, come WPA2 |
| Aperta | Sì, ma solo se richiesto in modo esplicito |
| Solo WPA3 | Non ancora |
| WEP, primo WPA, o WPA2 insieme a TKIP | No: cifrature superate |
| Aziendale, con nome utente | No |

Un router impostato su «WPA/WPA2 misto» di solito usa TKIP per i messaggi diretti a tutti. NOVA OS lo rifiuta: va impostato su «solo WPA2» o «WPA2/WPA3».

## Uso della libreria

```rust
let mut scan = Scan::new();
scan.receive(&message, reception);          // ogni messaggio ricevuto durante la ricerca
let network = &scan.networks()[0];          // dal segnale più forte

let passphrase = Passphrase::new("…", &ssid)?;
let mut station = Station::new(address);
station.connect(network, &ssid, &Credentials::Passphrase(passphrase), random, now)?;
```

`Station` non usa la radio e non legge l'orologio. Chi la usa:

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

La rete non dice che la password è sbagliata: lo si deduce quando smette di rispondere, o chiude, dopo aver ricevuto la prima firma.

## Sicurezza

- **Password:** si unisce subito al nome della rete. Il risultato vale solo per quella rete, si azzera quando non serve e non compare nei messaggi di errore.
- **Rete con lo stesso nome:** una rete aperta non può prendere il posto di quella protetta, perché chi si collega indica anche la protezione attesa.
- **Annunci alterati:** la protezione annunciata si confronta con quella firmata durante l'accordo sulle chiavi. Se è diversa, il collegamento si chiude.
- **Messaggi ripetuti:** ogni numero vale una volta. Una richiesta ripetuta non rimette in uso le stesse chiavi, come sfruttava l'attacco KRACK del 2017.
- **Messaggi divisi o raggruppati:** rifiutati. Sono la base degli attacchi FragAttacks del 2021.
- **Chiave comune:** chi è nella stessa rete la conosce. Con quella si accettano solo messaggi diretti a tutti, mai a un solo computer.

## Limiti attuali

- Un estraneo può interrompere il collegamento con un falso messaggio di chiusura. WPA2 non lo impedisce: la protezione arriva con WPA3.
- La cifratura usa il processore, non la scheda.
- Solo le velocità di base, fino a 54 Mbit/s, e nessuna priorità.
- Se la rete rinnova la chiave principale, il collegamento si chiude e va ripetuto. Quella comune invece si rinnova.
- Se la rete cambia canale bisogna cercarla di nuovo.

## Prove

Solo su Linux, con `cargo test -p nova-wifi`:

- password, chiavi e cifratura confrontate con i valori pubblicati nella norma 802.11, allegato J;
- un router simulato, che usa le librerie di cifratura senza passare dal codice della libreria, per collegamento, dati e casi di errore o attacco descritti sopra;
- [dati alterati](../development/prove-con-dati-alterati.md): `wifi-reti` e `wifi-collegamento`.

Nessun router vero e nessuna scheda sono stati ancora usati.
