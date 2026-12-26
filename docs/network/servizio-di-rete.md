# Servizio di rete

`network/nova-network-service` è l'unico programma che usa la scheda di rete e i [protocolli TCP/IP](protocolli.md). Gli altri gli chiedono le connessioni con [`std::net`](../development/libreria-standard.md#rete) o, senza la libreria standard, con `network/nova-net-client`. I motivi e le misure sono nella decisione [0035](../decisions/0035-collocazione-della-rete.md).

## Chi può usarla

Il sistema avvia il servizio se il computer ha una scheda con un driver; altrimenti funziona senza rete.

1. Il servizio dichiara `dispositivo = rete` e riceve dal programma iniziale il canale verso il driver.
2. Ogni sessione riceve un canale verso il servizio.
3. Un'applicazione con il [permesso](../services/permessi.md) `rete` ne riceve uno proprio. **Le altre non hanno alcun modo di raggiungere la rete.** I motivi sono nella decisione [0036](../decisions/0036-permesso-di-rete.md).
4. Con il permesso `connessioni-in-ingresso` può anche farsi raggiungere da altri computer. Per tutte le altre il traffico in ingresso è bloccato, e con UDP arrivano solo le risposte: decisioni [0039](../decisions/0039-connessioni-in-ingresso.md) e [0040](../decisions/0040-messaggi-udp.md).

5. Senza il permesso `rete-locale` raggiunge Internet ma non i dispositivi vicini, come router, stampanti e altri computer di casa: decisione [0044](../decisions/0044-rete-locale.md).

## Come funziona

| Passaggio | Da che cosa passa |
|---|---|
| Configurazione della rete, richiesta di una connessione, di un nome, di una porta o di un canale per un altro programma | Messaggi, `network/nova-net-protocol` |
| Indirizzi di un nome | Un canale per ogni domanda, che riceve un solo messaggio |
| Connessioni in arrivo | Un canale per ogni porta, con un messaggio per connessione; chiudendolo si smette di ascoltare |
| Stato del cavo | Un canale che riceve lo stato attuale e poi ogni cambiamento |
| Dati di una connessione | Memoria condivisa: 32 KiB per direzione, più lo stato scritto dal servizio e le richieste scritte dal programma |
| Messaggi di una porta UDP | La stessa memoria condivisa. Ogni messaggio porta con sé lunghezza e indirizzo |
| Avvisi al servizio | Un evento, lo stesso per tutti i programmi |
| Avvisi al programma | Messaggi vuoti su un canale, che si chiude quando il servizio lascia la connessione o si interrompe |

Chi scrive segnala solo se la fila era vuota, chi legge solo se era piena, o senza posto per un altro messaggio UDP: negli altri casi l'altra parte non può essersi fermata.

## Regole

- **Ciò che un programma scrive nella memoria condivisa non è affidabile.** Un valore impossibile chiude la sua connessione o porta, e nient'altro.
- Al massimo 8 connessioni e porte UDP per programma e 16 in tutto; 4 nomi alla volta e 4 porte in ascolto per programma, 8 in tutto. Raggiunto il limite, chi si collega attende o viene rifiutato.
- Le porte UDP lasciate dal programma fanno subito posto a quelle nuove, anche a costo di perdere gli ultimi messaggi.
- Una connessione lasciata dal programma invia i dati rimasti e poi si chiude, entro 60 secondi. Lo stesso accade quando il programma termina.
- `127.0.0.1` e `::1` collegano i programmi di questo computer, anche senza indirizzo di rete. Attendere lì non richiede il permesso di farsi raggiungere, perché gli altri computer non possono arrivarci.
- Una connessione o una porta si chiude insieme al `Network` che l'ha aperta.
- Quando il cavo si ricollega il servizio chiede di nuovo gli indirizzi. Se restano gli stessi le connessioni continuano; quelli non confermati valgono altri 20 secondi.
- Sono nella rete locale gli indirizzi che non appartengono a Internet e quelli della rete a cui il computer è collegato. Il controllo riguarda l'indirizzo, anche quando il programma ha indicato un nome.
- Senza `rete-locale` un programma può comunque rispondere a chi, dalla rete locale, lo ha raggiunto. Con UDP vale per gli ultimi 64 indirizzi.
- Un messaggio UDP che non può partire, o diretto a un dispositivo non permesso, si perde, senza errori. Se il destinatario è nella rete locale e non si trova, gli altri messaggi della stessa porta attendono fino a due secondi.
- Se il driver si ferma o non segue il protocollo il servizio termina con un errore, perché il gestore lo riavvii. Le connessioni aperte si perdono e i programmi lo vengono a sapere.

## Prove

Su Linux: messaggi e valori errati; dati nell'ordine giusto anche quando i contatori ripartono da zero; due thread che si fermano appena possono e si scambiano 20 milioni di byte, per escludere segnali persi.

In QEMU, scenario `rete`:

- indirizzo, eco TCP di un byte e di 256 KiB, fine della connessione, attesa scaduta, indirizzi non utilizzabili;
- limiti per programma e in tutto, e posti che si liberano;
- richieste e memorie errate, mentre un altro programma continua a usare la rete;
- servizio fermato e sostituito, poi driver chiuso.

Scenario `permessi`: la stessa applicazione usa la rete, con la libreria standard, solo dopo il consenso dell'utente. Risponde la rete simulata da `network/nova-net-simulator`, che `cargo nova` collega a QEMU con un socket locale.

## Limiti

- Mancano i messaggi UDP a gruppi di computer (multicast) e gli indirizzi IPv6 validi solo sul cavo (`fe80::`).
- Mancano le regole per singolo indirizzo o porta e i profili di rete, per esempio casa e luogo pubblico.
- Un servizio della rete di casa pubblicato su Internet si raggiunge anche dall'indirizzo pubblico, senza `rete-locale`: il computer non può riconoscerlo.
- Se il servizio si interrompe, le applicazioni già avviate devono ripartire per usare di nuovo la rete.
