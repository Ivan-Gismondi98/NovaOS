# Wi-Fi

**In costruzione:** NOVA OS si collega a un router Linux in QEMU, con una scheda simulata. La rete si sceglie nelle [Impostazioni](../apps/impostazioni.md#wi-fi) o nei [Controlli rapidi](../apps/scrivania.md#controlli-rapidi). C'è anche il driver di una [scheda vera](#scheda-realtek), **mai ancora provato su un computer**. I motivi delle scelte sono nelle decisioni [0293](../decisions/0293-wifi-wpa2.md), [0294](../decisions/0294-servizio-wifi.md), [0279](../decisions/0279-wifi-wpa3.md), [0312](../decisions/0312-reti-wifi-e-password.md), [0316](../decisions/0316-driver-realtek-rtl8821ce.md), [0333](../decisions/0333-indirizzo-diverso-per-ogni-rete.md) e [0353](../decisions/0353-wifi-802-11n.md).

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
| Driver della radio | Trasmette, riceve, cambia canale e indirizzo, con il protocollo di `drivers/nova-radio` | Password e chiavi |
| Servizio `wifi`, `network/nova-wifi-service` | Cerca le reti, si collega e cifra | Connessioni dei programmi |
| [Servizio di rete](servizio-di-rete.md) | Usa il Wi-Fi come una scheda con il cavo | Password e radio |

Il servizio di rete usa il cavo quando è collegato, altrimenti il Wi-Fi. Nel passaggio l'indirizzo cambia e le connessioni aperte si chiudono.

## Velocità

| Velocità | Quando |
|---|---|
| 802.11a e g, fino a 54 Mbit/s | Sempre |
| 802.11n su canali da 20 MHz, fino a 65 Mbit/s per flusso, o 72 con la pausa breve | Se la offrono sia la rete sia il driver della scheda. Oggi solo la scheda simulata |

Con 802.11n la rete invia i messaggi a gruppi e ripete solo quelli persi, che arrivano quindi dopo i successivi. Il servizio:

- accetta i gruppi che la rete propone, fino a 64 messaggi per ognuna delle otto priorità;
- decifra ogni messaggio, poi lo rimette in ordine;
- attende un messaggio mancante per un decimo di secondo, poi prosegue.

La velocità in trasmissione la sceglie la scheda con il suo driver, che non la comunica al servizio.

## Scheda Realtek

`drivers/nova-wireless-driver` usa la **Realtek RTL8821CE** (`10ec:c821`), comune nei portatili economici dal 2017 in poi. Registri, code e radio sono in `drivers/nova-realtek-wifi`, che si prova anche su Linux.

- **Programma della scheda:** lo scrive Realtek e non è nel repository. `cargo nova usb` e `cargo nova desktop` lo scaricano, ne controllano l'impronta e lo mettono nel driver. Le immagini delle prove non lo contengono.
- **Canali:** da 1 a 13, da 36 a 64 e da 100 a 140. Da 52 in su, dove ci sono anche i radar, trasmette solo se negli ultimi 30 secondi ha sentito un punto di accesso.
- **Velocità:** da 6 a 54 Mbit/s, secondo la forza del segnale. 802.11n resta spento finché il driver non è provato su una scheda vera.
- **Se non parte:** con i [messaggi sullo schermo](../boot/avvio-da-chiavetta.md#se-il-computer-non-parte) compare «Wi-Fi Realtek pronto», oppure «Driver interrotto» con il motivo.

Mancano: velocità più alte, correzione con la temperatura, risparmio energetico, Bluetooth e le schede Realtek simili.

Nessuna macchina virtuale simula questa scheda. È stata provata così:

- **su Linux**, con `cargo test -p nova-realtek-wifi`, contro una scheda simulata: accensione, consegna del programma, canali, collegamento, guasti e dati alterati;
- **confronto con il driver di Linux**, eseguito a parte sulla stessa scheda simulata: gli stessi valori nei registri per accensione, canali e sensibilità, tranne le differenze volute (Bluetooth, cifratura, velocità più alte), e la stessa lettura di 200.000 messaggi casuali;
- **in QEMU, una volta e con una modifica temporanea**: il driver completo, con la scheda simulata al posto dei registri, ha superato lo scenario `wifi`, con lo stesso router Linux.

Restano da verificare su un computer vero la radio, gli interrupt e la stabilità.

## Scelta della rete

La sessione di un utente riceve un canale verso il servizio; un ospite no, e nemmeno le applicazioni. Si usa con `network/nova-wifi-client`:

| Richiesta | Risposta |
|---|---|
| `search` | Subito. La ricerca è finita quando cambia il numero in `state` |
| `networks` | Reti vicine, ognuna una sola volta: nome, segnale e protezione |
| `connect` | Subito. Senza password la rete deve essere aperta. Di una rete nascosta va detto che lo è |
| `connect_saved` | Subito, con la password conservata |
| `saved` | Nomi delle reti conservate dall'utente, mai le password |
| `forget` | Elimina una rete conservata. Se è in uso il computer la lascia |
| `disconnect` | Lascia la rete. Quelle conservate restano, ma il computer non vi torna da solo fino al prossimo accesso |
| `state` | Che cosa sta facendo, perché l'ultimo collegamento non è riuscito, segnale e rete scelta |

- Se la rete scompare il servizio la cerca da solo e si ricollega, anche dopo che la sessione è finita.
- Una password accettata si conserva tra i [segreti](../services/segreti.md) dell'utente che l'ha scritta. Nessuna risposta la contiene.
- Dopo l'accesso il servizio si collega da solo alla rete conservata con il segnale più forte. Se non riesce riprova ogni 30 secondi.
- Una rete aperta non si conserva: il computer non vi torna mai da solo.
- Una rete nascosta si chiama per nome solo se è stata aggiunta come tale, perché chi è vicino sente quel nome.
- Alla fine della sessione il computer resta collegato, ma il servizio non può più leggere i segreti.
- Il [registro delle operazioni](../services/registro-delle-operazioni.md) riceve chi ha scelto una rete e con quale esito, non quale rete.

## Indirizzo del computer

I messaggi radio contengono in chiaro l'indirizzo della scheda. NOVA OS non trasmette quello del costruttore, a meno che l'utente non lo scelga:

| Quando | Indirizzo |
|---|---|
| Cerca le reti senza essere collegato | Nuovo a ogni ricerca |
| Rete con password | Casuale e diverso per ogni rete, sempre lo stesso per quella. Si conserva con la password |
| Rete aperta | Nuovo ogni volta che la si sceglie |
| Rete per cui si sceglie l'indirizzo della scheda | Quello del costruttore, con quella rete e nelle ricerche fatte mentre è collegata |

La scelta è nella pagina [Wi-Fi](../apps/impostazioni.md#wi-fi) delle Impostazioni, dove si legge anche l'indirizzo in uso. Se la rete è collegata, il computer vi entra di nuovo.

Dimenticando una rete si dimentica anche l'indirizzo.

## Uso della libreria

`Wireless` sceglie il canale, cerca le reti, ne tiene l'elenco e si ricollega. Per un solo collegamento bastano `Scan` e `Station`:

```rust
let mut scan = Scan::new();
scan.receive(&message, reception);          // ogni messaggio ricevuto durante la ricerca
let network = &scan.networks()[0];          // dal segnale più forte

let passphrase = Passphrase::new("…", &ssid)?;
let mut station = Station::new(address, None);          // solo le velocità di base
station.connect(network, &ssid, &Credentials::Passphrase(passphrase), random, now)?;
```

Nessuna delle tre usa la radio o legge l'orologio. Chi usa `Station`:

- trasmette ciò che restituisce `transmit`, dopo ogni altra chiamata;
- consegna a `receive` ogni messaggio ricevuto, senza la somma di controllo finale, e ne ottiene pacchetti Ethernet. Gli altri che un messaggio sblocca si leggono con `packet`, anche dopo `tick`;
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
- **Da WPA3 a WPA2:** se tra i router con quel nome uno offre WPA3, quelli con il solo WPA2 sono ignorati. Vale anche dopo un riavvio, se la rete è conservata.
- **Falsa chiusura:** con WPA3, e con WPA2 se la rete lo permette, una chiusura non cifrata non vale. Il computer chiede alla rete se è vera: se risponde si continua, altrimenti dopo un secondo il collegamento si chiude.
- **Annunci alterati:** la protezione annunciata si confronta con quella firmata durante l'accordo sulle chiavi. Se è diversa, il collegamento si chiude.
- **Messaggi ripetuti:** ogni numero vale una volta. Una richiesta ripetuta non rimette in uso le stesse chiavi, come sfruttava l'attacco KRACK del 2017.
- **Messaggi divisi in parti, o con più pacchetti:** rifiutati, anche se cifrati. Sono la base degli attacchi FragAttacks del 2021.
- **Gruppi di messaggi:** il numero che ne dà l'ordine non è autenticato. Il servizio mette in fila solo messaggi già decifrati, e quando escono controlla il numero della cifratura, separato per ogni priorità: uno ripetuto non passa neanche con un ordine diverso.
- **Chiave comune:** chi è nella stessa rete la conosce. Con quella si accettano solo messaggi diretti a tutti, mai a un solo computer.

## Limiti attuali

- Se una rete WPA2 non protegge i messaggi di controllo, un estraneo può interrompere il collegamento con una falsa chiusura.
- WPA3 usa la sola curva P-256, quella che ogni router deve avere. La libreria che la calcola, `p256`, non è mai stata esaminata da esperti indipendenti.
- Con una chiave di 64 cifre esadecimali al posto della password si usa WPA2: WPA3 richiede la password.
- La cifratura usa il processore, non la scheda.
- 802.11n funziona solo con la scheda simulata, su canali da 20 MHz. Mancano i canali da 40 MHz, 802.11ac e successivi.
- NOVA OS riceve gruppi di messaggi ma non ne propone per ciò che trasmette, e dà a tutto la stessa priorità.
- Con WPA2, se la rete non protegge i messaggi di controllo, un estraneo può proporre un accordo falso sui gruppi: può rallentare il collegamento, non leggere o ripetere dati.
- Se la rete rinnova la chiave principale, il collegamento si chiude e va ripetuto. Quella comune invece si rinnova.
- Se la rete cambia canale il collegamento si interrompe finché una ricerca non la ritrova.
- Prima dell'accesso di un utente il Wi-Fi non è collegato.
- Ogni utente conserva al massimo 32 reti.
- L'indirizzo si vede e si sceglie solo dopo il primo collegamento riuscito. Una rete che ammette solo i computer in un elenco va quindi aperta per un momento, per la prima volta.
- L'ultima parte degli indirizzi IPv6 cambia a ogni avvio, non da una rete all'altra.
- Mancano la pagina di accesso delle reti pubbliche e il passaggio tra più router della stessa rete senza interruzioni.

## Prove

Su Linux, con `cargo test -p nova-wifi`:

- password, chiavi e cifratura confrontate con i valori pubblicati nella norma 802.11, allegato J, anche per lo scambio di WPA3;
- un router simulato, che usa le librerie di cifratura senza passare dal codice della libreria, per collegamento, dati e casi di errore o attacco descritti sopra;
- 802.11n: richiesta solo se la offrono entrambi, gruppi in disordine, messaggi persi, ripetuti con un altro ordine, alterati, divisi in parti o con più pacchetti, accordi falsi;
- ricerca su tutti i canali, scelta tra più router con lo stesso nome, ritorno alla rete, indirizzo diverso per ogni rete;
- [dati alterati](../development/prove-con-dati-alterati.md): `wifi-reti`, `wifi-collegamento`, `wifi-wpa3` e `wifi-gruppi`.

In QEMU, scenario `wifi`, con un router in un'altra macchina virtuale, su cui girano Linux 6.8 e `hostapd` 2.10:

- ricerca di cinque reti: una WPA2, una aperta, due WPA3, che usano la password in modi diversi, e una nascosta;
- password sbagliata, password per la rete aperta e rete assente: rifiutate con il motivo giusto;
- collegamento, indirizzo assegnato dal router e connessione TCP, che continua durante un'altra ricerca;
- un milione di byte in andata e ritorno, che il router invia con [802.11n](#prova-di-80211n);
- router spento per tre secondi: il computer si ricollega da solo e la stessa connessione riprende;
- cavo collegato e poi scollegato: si passa dal cavo e si torna al Wi-Fi, rimasto collegato;
- rete lasciata: il router non si raggiunge più;
- su ciascuna rete WPA3: password sbagliata, collegamento e connessione TCP, che continua dopo una falsa chiusura inviata da un estraneo;
- rete nascosta: assente finché non si dice che lo è, poi collegata;
- password conservate solo dopo il collegamento, usate di nuovo e dimenticate;
- al secondo accesso il computer si collega da solo; dimenticata quella rete, trova la nascosta.

Nello scenario `impostazioni-wifi`, con lo stesso router e confrontando ogni punto dello schermo con l'immagine attesa:

- `mario` sceglie una rete WPA3, sbaglia la password, la corregge e si collega; dai Controlli rapidi lascia la rete e la ritrova senza riscriverla;
- `anna` trova il computer collegato, ma non vede le reti conservate da `mario`;
- sul disco e nel registro non si leggono né la password né il nome della rete.

`cargo nova` porta i messaggi da una macchina all'altra e li legge tutti: la prova fallisce se le password o il testo inviato passano in chiaro, se quelli cifrati sono troppo pochi, se si sente l'indirizzo del costruttore con una rete per cui non è stato scelto o se il computer non verifica le false chiusure. Nello scenario `wifi` controlla anche che ogni rete veda un indirizzo diverso, lo stesso anche dopo un nuovo accesso, e che le ricerche ne usino altri. La scheda simulata, come una vera, sente solo i messaggi per l'indirizzo scelto.

In questi due scenari la scheda è una Ethernet di QEMU che trasporta messaggi Wi-Fi: non prova radio, distanza, disturbi e velocità. Nessuna scheda e nessun router veri sono stati ancora usati. La prima volta la prova scarica circa 150 MB di [pacchetti di Ubuntu](../../LICENSES/README.md#router-per-la-prova-del-wi-fi).

### Prova di 802.11n

Nello scenario `wifi` Linux dice con quale velocità trasmette ogni messaggio, e `cargo nova` ritarda di proposito uno dei messaggi a gruppi ogni venti circa. La prova fallisce se NOVA OS non accetta i gruppi, se meno di 500 messaggi di dati usano una velocità oltre 54 Mbit/s o se il router deve ripetere i dati in ritardo. Risultati del 30 dicembre 2026:

| Prova | Messaggi a 65 Mbit/s (MCS 7) | A gruppi | In ritardo | Dati ripetuti da TCP |
|---|---:|---:|---:|---:|
| Com'è ora | 1011 | 938 | 46 | 0 |
| Scheda senza 802.11n, per confronto | 0 | 0 | 0 | 0 |
| Senza rimettere in ordine, per confronto | 922 | 849 | 42 | 36 |

**Che cosa non dimostra:**

- **La velocità reale.** I messaggi viaggiano su un cavo simulato: 65 Mbit/s è la velocità che Linux dichiara e userebbe in aria. In emulazione i dati passano a una velocità che cambia da una prova all'altra, da 5 a 11 Mbit/s, e che con la scheda senza 802.11n è stata di 6,9: non è una misura della radio.
- **La scelta della velocità.** La fissa la prova, con il comando che userebbe chi configura il router. Da solo Linux resta quasi sempre alla più lenta, 6,5 Mbit/s, perché la sua radio simulata non gli dice se i gruppi sono arrivati. La usa però solo se NOVA OS ha dichiarato di riceverla, come mostra la seconda riga.
- **La trasmissione da NOVA OS.** La scheda simulata non ha una velocità in uscita.
- **I gruppi in aria.** Linux li concorda e numera i messaggi, ma la sua radio simulata li consegna uno alla volta. Separarli spetta comunque alla scheda.
