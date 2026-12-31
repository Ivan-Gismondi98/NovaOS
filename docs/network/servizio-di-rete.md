# Servizio di rete

`network/nova-network-service` è l'unico programma che usa la scheda di rete e i [protocolli TCP/IP](protocolli.md). Gli altri gli chiedono le connessioni con [`std::net`](../development/libreria-standard.md#rete) o, senza la libreria standard, con `network/nova-net-client`. I motivi e le misure sono nella decisione [0035](../decisions/0035-collocazione-della-rete.md).

## Chi può usarla

Il sistema avvia il servizio se il computer ha una scheda con un driver, o alloggiamenti in cui collegarla in seguito; altrimenti funziona senza rete.

1. Il servizio dichiara `dispositivo = rete` e riceve dal programma iniziale il canale verso il driver.
2. Ogni sessione riceve un canale verso il servizio.
3. Un'applicazione con il [permesso](../services/permessi.md) `rete` ne riceve uno proprio. **Le altre non hanno alcun modo di raggiungere la rete.** I motivi sono nella decisione [0036](../decisions/0036-permesso-di-rete.md).
4. Con il permesso `connessioni-in-ingresso` può anche farsi raggiungere da altri computer. Per tutte le altre il traffico in ingresso è bloccato, e con UDP arrivano solo le risposte: decisioni [0039](../decisions/0039-connessioni-in-ingresso.md) e [0040](../decisions/0040-messaggi-udp.md).

5. Senza il permesso `rete-locale` raggiunge Internet ma non i dispositivi vicini, come router, stampanti e altri computer di casa: decisione [0044](../decisions/0044-rete-locale.md).

6. In una rete pubblica gli altri computer non raggiungono comunque le applicazioni, e il [firewall](#firewall) può bloccare altro.

I dati passano come li invia il programma: per cifrarli c'è [`nova-tls`](connessioni-cifrate.md).

## Firewall

I permessi concedono, le regole possono soltanto togliere: l'ordine non conta e due regole non si contraddicono. I motivi sono nella decisione [0121](../decisions/0121-firewall.md).

Una rete è **pubblica** finché un amministratore non la indica come **privata**. Si riconosce dall'indirizzo della scheda del router. In una rete pubblica, o non ancora riconosciuta, nessuno raggiunge le applicazioni, nemmeno quelle con il permesso `connessioni-in-ingresso`.

Una regola ha sei campi; `*` significa qualsiasi valore:

```text
standard/editor uscita pubblica tcp 192.0.2.0/24 80-443
```

| Campo | Valori |
|---|---|
| Applicazione | Profilo e nome. Con `*` la regola vale anche per le parti del sistema |
| Direzione | `uscita` se inizia l'applicazione, `ingresso` se iniziano gli altri |
| Rete | `pubblica` o `privata` |
| Protocollo | `tcp` o `udp` |
| Indirizzi | Degli altri computer, con il numero di bit che contano |
| Porte | Di chi riceve la connessione o il messaggio |

- Le conserva il [servizio dei permessi](../services/permessi.md), in `permessi/firewall.txt`: 256 regole e 64 reti private al massimo. Il servizio di rete le legge e non può modificarle.
- Le modifica un amministratore dopo aver ripetuto la password, per cinque minuti. Ogni modifica finisce nel [registro delle operazioni](../services/registro-delle-operazioni.md).
- Una regola vale per sempre o fino al prossimo avvio. Se un'altra blocca già lo stesso traffico viene rifiutata; una più ampia sostituisce quelle che comprende.
- Una modifica vale subito, e interrompe anche le connessioni aperte che non sono più permesse.
- Il canale che un'applicazione consegna a un altro programma segue le stesse regole.
- I collegamenti di questo computer con sé stesso non sono mai bloccati.
- Finché le regole non sono state lette, le applicazioni non usano la rete. Se poi il servizio dei permessi si interrompe valgono le ultime.

## Nomi cifrati

Di solito gli indirizzi dei nomi li dà il server indicato dalla rete, in chiaro. Un amministratore può invece scegliere un server che usa DNS su TLS, dalla [pagina Rete](../apps/impostazioni.md#rete): indirizzo e nome del certificato. All'inizio nessuno è scelto. I motivi sono nella decisione [0283](../decisions/0283-nomi-cifrati.md).

1. Il servizio dei permessi conserva la scelta in `firewall.txt`, con la riga `nomi 9.9.9.9 dns.esempio.it`.
2. Il servizio di rete non traduce più i nomi: li passa a `nomi-cifrati`, che è `network/nova-encrypted-names`.
3. `nomi-cifrati` si collega alla porta 853, controlla il certificato, anche che [non sia revocato](connessioni-cifrate.md#certificati-revocati), e solo allora invia le domande, tutte lunghe un multiplo di 128 byte.

**Nessun nome torna in chiaro.** Se il server non risponde, non dimostra di essere quello scelto, o il servizio si interrompe, il nome resta senza indirizzo. La pagina Rete dice perché.

Con i nomi cifrati un programma può chiedere anche le [chiavi per nascondere il nome del sito](connessioni-cifrate.md#nome-del-sito-nascosto) quando ci si collega. NOVA Browser lo fa per ogni sito cifrato. Se la domanda non riceve risposta il programma riceve un errore, e non la notizia che le chiavi mancano.

## Come funziona

| Passaggio | Da che cosa passa |
|---|---|
| Configurazione della rete, richiesta di una connessione, di un nome, di una porta o di un canale per un altro programma | Messaggi, `network/nova-net-protocol` |
| Indirizzi di un nome, o chiavi per nasconderlo | Un canale per ogni domanda, che riceve un solo messaggio |
| Connessioni in arrivo | Un canale per ogni porta, con un messaggio per connessione; chiudendolo si smette di ascoltare |
| Stato del cavo | Un canale che riceve lo stato attuale e poi ogni cambiamento |
| Dati di una connessione | Memoria condivisa: 32 KiB per direzione, più lo stato scritto dal servizio e le richieste scritte dal programma |
| Messaggi di una porta UDP | La stessa memoria condivisa. Ogni messaggio porta con sé lunghezza e indirizzo |
| Avvisi al servizio | Un evento, lo stesso per tutti i programmi |
| Avvisi al programma | Messaggi vuoti su un canale, che si chiude quando il servizio lascia la connessione o si interrompe |

Chi scrive segnala solo se la fila era vuota, chi legge solo se era piena, o senza posto per un altro messaggio UDP: negli altri casi l'altra parte non può essersi fermata.

## Regole

- **Ciò che un programma scrive nella memoria condivisa non è affidabile.** Un valore impossibile chiude la sua connessione o porta, e nient'altro.
- Al massimo 32 connessioni e porte UDP per programma e 48 in tutto; 8 nomi alla volta per programma e 16 in tutto; 4 porte in ascolto per programma e 8 in tutto. Raggiunto il limite, chi si collega attende o viene rifiutato.
- Le porte UDP lasciate dal programma fanno subito posto a quelle nuove, anche a costo di perdere gli ultimi messaggi.
- Una connessione lasciata dal programma invia i dati rimasti e poi si chiude, entro 60 secondi. Lo stesso accade quando il programma termina.
- `127.0.0.1` e `::1` collegano i programmi di questo computer, anche senza indirizzo di rete. Attendere lì non richiede il permesso di farsi raggiungere, perché gli altri computer non possono arrivarci.
- Una connessione o una porta si chiude insieme al `Network` che l'ha aperta.
- Quando il cavo si ricollega il servizio chiede di nuovo gli indirizzi. Se restano gli stessi le connessioni continuano; quelli non confermati valgono altri 20 secondi. Se passando per il Wi-Fi il computer si presenta con un altro indirizzo della scheda, lascia subito quelli di prima e le connessioni si chiudono.
- Sono nella rete locale gli indirizzi che non appartengono a Internet e quelli della rete a cui il computer è collegato. Il controllo riguarda l'indirizzo, anche quando il programma ha indicato un nome.
- Senza `rete-locale` un programma può comunque rispondere a chi, dalla rete locale, lo ha raggiunto. Con UDP vale per gli ultimi 64 indirizzi.
- Un messaggio UDP che non può partire, o diretto a un dispositivo non permesso, si perde, senza errori. Se il destinatario è nella rete locale e non si trova, gli altri messaggi della stessa porta attendono fino a due secondi.
- Le connessioni con computer lontani usano fino a 8 MB di memoria [facoltativa](../decisions/0402-connessioni-con-computer-lontani.md). Se il computer non può darla funzionano lo stesso, più lente.

## Schede collegate e tolte

- Se la scheda viene tolta, o il suo driver si ferma o non segue il protocollo, il servizio continua come con un cavo scollegato. Connessioni e porte restano aperte, e i programmi di questo computer comunicano ancora tra loro.
- Quando arriva una scheda il servizio chiede di nuovo gli indirizzi. Con la stessa scheda le connessioni riprendono; con un'altra la rete di solito assegna un indirizzo diverso, e allora si chiudono.
- Si usa una scheda alla volta. Una seconda serve solo quando manca la prima.
- Il [Wi-Fi](wifi.md) si usa quando il cavo manca o è scollegato. Anche questo passaggio cambia l'indirizzo.
- La rete torna pubblica finché il router non viene riconosciuto.

I motivi sono nella decisione [0190](../decisions/0190-rete-a-computer-acceso.md).

## VPN

Il servizio della [VPN](vpn-wireguard.md), e nessun altro, può chiedere di affidargli il traffico. I pacchetti passano da una memoria condivisa, come i messaggi UDP. Reti e indirizzi, senza chiavi, restano in un file nella cartella `rete` finché l'utente non si scollega: se il servizio di rete si interrompe, riparte con quel traffico già fermo.

## Prove

Su Linux: messaggi e valori errati; dati nell'ordine giusto anche quando i contatori ripartono da zero; due thread che si fermano appena possono e si scambiano 20 milioni di byte, per escludere segnali persi.

In QEMU, scenario `rete`:

- indirizzo, eco TCP di un byte e di 256 KiB, fine della connessione, attesa scaduta, indirizzi non utilizzabili;
- limiti per programma e in tutto, e posti che si liberano;
- richieste e memorie errate, mentre un altro programma continua a usare la rete;
- servizio fermato e sostituito, poi scheda chiusa: il computer comunica ancora con sé stesso.

Scenario `wifi`: dal [Wi-Fi](wifi.md#prove) al cavo e ritorno.

Scenario `schede-a-caldo`: una scheda collegata a computer acceso, poi tolta e ricollegata durante una connessione, che riprende.

Scenario `nomi-cifrati`: un server con il certificato di un altro non riceve nessun nome, e i programmi non trovano gli indirizzi; lo stesso vale per uno con il certificato revocato; con quello giusto sì. La rete simulata controlla che nessun nome sia passato in chiaro.

Scenario `browser-nome-nascosto`: le chiavi dei siti, chieste al server cifrato, bastano a non far leggere il nome sul cavo.

Scenario `vpn`: vedere [VPN WireGuard](vpn-wireguard.md#prove).

Scenario `permessi`: regole aggiunte e tolte mentre le connessioni sono aperte, rete pubblica e poi privata, biglietti non validi. Poi la stessa applicazione usa la rete, con la libreria standard, solo dopo il consenso dell'utente. Risponde la rete simulata da `network/nova-net-simulator`, che `cargo nova` collega a QEMU con un socket locale.

## Limiti

- Mancano i messaggi UDP a gruppi di computer (multicast) e gli indirizzi IPv6 validi solo sul cavo (`fe80::`).
- Dalle [Impostazioni](../apps/impostazioni.md#rete) si scelgono la fiducia nella rete e le applicazioni bloccate. Le regole con indirizzi e porte si creano solo con `services/nova-permissions-client`.
- Se il servizio dei permessi si interrompe e riparte, le regole temporanee si perdono.
- Chi conosce l'indirizzo della scheda di un router può imitarlo. Le reti con il solo IPv6 restano pubbliche.
- I nomi cifrati sono provati con un server simulato, mai con uno vero. Non nascondono l'indirizzo del sito. Il nome che le connessioni dichiarano all'inizio lo nasconde solo NOVA Browser, e solo con i siti che lo permettono.
- Le regole non riguardano la traduzione dei nomi, che il servizio di rete chiede per conto dei programmi.
- Un servizio della rete di casa pubblicato su Internet si raggiunge anche dall'indirizzo pubblico, senza `rete-locale`: il computer non può riconoscerlo.
- Se il servizio si interrompe, le applicazioni già avviate devono ripartire per usare di nuovo la rete. Quelle avviate dopo la trovano subito: vedere [Se un servizio si interrompe](../apps/gestore-delle-applicazioni.md#se-un-servizio-si-interrompe).
