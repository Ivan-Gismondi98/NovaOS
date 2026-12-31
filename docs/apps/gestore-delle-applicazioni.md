# Gestore delle applicazioni

Avvia, controlla e ferma le applicazioni di una sessione. È il programma della sessione: riceve i canali dell'utente e avvia la scrivania, cioè il programma con cui l'utente usa il computer. Le scelte e i motivi sono nella [decisione 0063](../decisions/0063-gestore-delle-applicazioni.md).

| Parte | Compito |
|---|---|
| `applications/nova-app-manager` | Il gestore, eseguito da `userland/nova-session` |
| `applications/nova-app-protocol`, `nova-app-client` | Messaggi e accesso per la scrivania |
| `userland/nova-launcher` | Controllo della firma e avvio isolato di un'applicazione |

```text
NOVA OS ── canali dell'utente ──> sessione, con il gestore ──> applicazioni, ognuna isolata
                                       ^        │
                    "avvia questa"     │        v
                                       └── scrivania
```

## Che cosa riceve la scrivania

- La cartella personale come `/dati` e `/programmi` in sola lettura. Se il sistema e i dati stanno in volumi diversi, anche `/programmi/applicazioni`, con le applicazioni installate dagli utenti.
- I canali per identità, [pacchetti](pacchetti.md) e applicazioni.
- **Non** riceve quelli di permessi, segreti, rete e audio: può solo chiedere al gestore di usarli per un'applicazione installata, e per i [Controlli rapidi](scrivania.md#controlli-rapidi) leggere lo stato della rete e cambiare il volume. Riceve un ingresso al servizio della [VPN](../network/vpn-wireguard.md), per le sole VPN dell'utente.
- Riceve un ingresso al [servizio grafico](../display/finestre.md#collegamento) per le proprie finestre. Non può leggere lo schermo, né gli appunti copiati da altri.

È la [scrivania](scrivania.md) di NOVA OS. Senza `programmi/scrivania` la sessione saluta l'utente e termina.

Se si interrompe, il gestore ne avvia un'altra e le applicazioni restano aperte: vedere [Se si interrompe](scrivania.md#se-si-interrompe).

## Richieste

| Richiesta | Risultato |
|---|---|
| Valutare | Che cosa un'applicazione può usare e che cosa va ancora chiesto all'utente |
| Scegliere | Registra la risposta dell'utente, solo per le risorse che il manifesto dichiara |
| Avviare | Numero dell'applicazione avviata, con ciò che risulta concesso in quel momento |
| Elencare | Applicazioni avviate |
| Aprire il Cestino | Avvia [RustyFiles](rustyfiles.md) sul Cestino, o glielo indica se è già aperto |
| Aprire un'applicazione altrove | Solo dalla [shell](shell.md#applicazioni): avvisa la scrivania, che la apre come dal dock |
| Mostrare un documento | Avvia RustyFiles su una cartella o su un file dei documenti, o glielo indica se è già aperto. Rifiuta ogni altro percorso |
| Cercare tra i documenti | Come la precedente, con un testo da cercare |
| Fermare | Interrompe subito l'applicazione e i programmi che ha avviato: ciò che non è salvato va perso |

Quando un'applicazione finisce la scrivania riceve un avviso, con il codice di uscita, l'indicazione che si è interrotta oppure che l'ha fermata chi usa il computer. Quando l'utente esce dalla scrivania il gestore ferma tutto e la sessione si chiude.

## Servizi dei pacchetti

Un'applicazione può richiedere un [servizio](pacchetti.md#servizi), cioè un altro pacchetto senza finestra. Il gestore lo avvia con la prima che lo richiede, e ne tiene uno solo. A ognuna consegna un canale, e al servizio l'altro capo con l'identificativo di chi chiede. Dopo l'ultima chiude l'ingresso: il servizio ha 5 secondi per finire, poi viene fermato.

La scrivania lo vede tra le applicazioni avviate e può fermarlo, ma non avviarlo. I motivi sono nella [decisione 0363](../decisions/0363-servizi-delle-applicazioni.md).

## Se un servizio si interrompe

Rete, audio, suoni di sistema, orologio, pacchetti e aggiornamenti ripartono da soli, ma il canale che la sessione aveva si chiude. Il gestore se ne accorge alla richiesta successiva e ne chiede un altro al programma iniziale, che lo concede solo per questi servizi e con gli stessi diritti del primo. Le applicazioni avviate da quel momento, i Controlli rapidi e le Impostazioni ritrovano così il servizio, senza uscire dalla sessione. I motivi sono nella [decisione 0228](../decisions/0228-servizi-ritrovati.md).

- Un'applicazione già aperta conserva il canale chiuso: per usare di nuovo quel servizio va riaperta.
- Lo stesso vale per la scrivania, che può non installare più un pacchetto finché l'utente non esce e rientra.
- Permessi, segreti e identità non si ritrovano: dipendono dalla password scritta all'ingresso. Il [servizio grafico](../display/finestre.md#collegamento), le preferenze e la VPN hanno già un ingresso proprio.

Prova: scenario `servizi-ritrovati`. Un'applicazione usa la rete e la interrompe, un'altra la trova di nuovo; poi si interrompe l'audio, e il volume torna regolabile.

## Caratteri installati a parte

Un'applicazione con finestre riceve i [caratteri installati](pacchetti.md#caratteri) in sola lettura. Il gestore ne conserva una copia per tutta la sessione e la controlla a ogni avvio: ne chiede una nuova quando la versione cambia e la lascia quando il pacchetto non c'è più. Se il servizio dei pacchetti non risponde, l'applicazione si apre con ciò che c'è già.

## Controlli a ogni avvio

1. La firma del pacchetto è valida e il manifesto è quello firmato.
2. Il programma ha l'impronta indicata nel pacchetto.
3. Le applicazioni richieste sono presenti, firmate e in una versione adatta.

Gli altri file si controllano soltanto durante l'installazione: rileggerli a ogni avvio rallenterebbe le applicazioni grandi. **La firma protegge da file alterati, non da chi può riscrivere l'intero disco**, che potrebbe sostituire anche la firma: servirà la cifratura del disco.

## Applicazioni del sistema

Le applicazioni di NOVA OS stanno in `/programmi/sistema`, nel volume del sistema, che nessun programma può scrivere e che si aggiorna intero. Non hanno quindi una firma propria. Se un pacchetto installato ha lo stesso identificativo si avvia quella del sistema.

Sono isolate come le altre. [RustyFiles](rustyfiles.md) riceve in più i documenti e i dischi esterni. Le sole [Impostazioni](impostazioni.md) ricevono in più l'ingresso alle preferenze, un canale con cui cambiare i suoni di sistema, quello della sessione verso il servizio delle identità e uno con cui valutare e scegliere i permessi, ma non avviare o fermare applicazioni. Entrambe si aprono una sola volta: un altro avvio restituisce lo stesso numero.

RustyTerminal, quando contiene la shell del sistema, riceve un canale con cui chiedere alla scrivania di aprire un'applicazione, tranne RustyShot. Non può avviarla da sé, né sapere quali sono in esecuzione.

[RustyDisks](rustydisks.md) riceve l'elenco dei dischi esterni e il canale di un [servizio di riparazione](../storage/riparazione-dischi.md) avviato soltanto per lei. Può chiederne l'apertura anche RustyFiles.

[RustySecurity](rustysecurity.md) riceve il canale verso il servizio delle identità, che le apre il [registro delle operazioni](../services/registro-delle-operazioni.md) dopo la password di un amministratore, e legge firewall e versioni del sistema. Al gestore può chiedere solo lo stato della rete.

[RustyStore](rustystore.md) riceve i servizi `pacchetti` e `identita`: per installare serve comunque la password di un amministratore.

[RustyPhotos](rustyphotos.md) riceve in `/immagini` la cartella dell'immagine da mostrare, in sola lettura. RustyFiles e la scrivania possono chiedere di aprirne una indicandone il percorso: il gestore accetta soltanto un file dentro ai documenti. RustyFiles non può avviare altre applicazioni.

## Che cosa vede un'applicazione

| Percorso | Contenuto |
|---|---|
| `/dati` | Cartella soltanto sua, per ogni utente |
| `/applicazione` | I propri file, in sola lettura |
| `/richieste/<nome>` | File delle applicazioni che richiede, in sola lettura |
| `/documenti` | Documenti dell'utente, se concessi |

Il resto dipende dai [permessi](../services/permessi.md).

Un'applicazione con finestre può chiedere all'utente un file, senza alcun permesso sui documenti: `Door::choose_file` di `display/nova-display-client`, poi `Pending` di `applications/nova-file-choice`. Il gestore apre la [finestra di sistema](../decisions/0205-finestra-per-scegliere-un-file.md), e all'applicazione arriva una copia del file scelto. Con `Door::save_file` e `Pending::save` è la finestra a [salvare un file](../decisions/0206-salvare-dove-vuole-l-utente.md) dove vuole l'utente. Con `Door::choose_password` NOVA Browser, e solo lui, chiede una [password di RustyVault](../decisions/0359-password-di-rustyvault-nel-browser.md).

Un'[applicazione per Linux](pacchetti.md#applicazioni-per-linux) vede in più le cartelle della propria `radice`, in sola lettura, e una `/tmp` soltanto sua. Parte da `/dati`, che è anche la sua cartella personale, e può usare fino a 128 MiB di memoria in tutto. Non riceve segreti, che non saprebbe usare, e apre [finestre](../compat/programmi-linux.md#finestre) solo se il manifesto lo prevede. Se si usa da riga di comando parte al suo posto [RustyTerminal](rustyterminal.md), che ha in più la memoria per la finestra. La esegue il traduttore `/programmi/compatibilita/linux`: se manca, l'avvio viene rifiutato e il resto funziona.

Un'applicazione con `motore = sì`, oggi solo [NOVA Browser](../browser/nova-browser.md), può eseguire il motore del proprio pacchetto. Si apre una volta sola, con fino a 112 thread, e soltanto se la sessione ha 700 MiB liberi: altrimenti la scrivania spiega che la memoria non basta.

## Prove

Su Linux: messaggi, manifesto, programma e firma sostituiti, applicazione richiesta assente o troppo vecchia.

In QEMU, scenario `applicazioni`: una scrivania di prova concede un permesso, avvia un'applicazione che ne richiede un'altra e ne riceve l'esito, ne ferma una e ne lascia una in corso. Vengono rifiutate un'applicazione alterata, una senza firma e una a cui manca ciò che richiede.

Scenario `linux-pacchetti`: una shell per Linux e le sue librerie, installate come applicazione, vedono solo le proprie cartelle, usano la rete solo dopo il permesso e vengono fermate.

## Limiti attuali

- La scrivania ferma un'applicazione senza avvisarla. Se ha una finestra, l'utente può chiederle di chiudersi dal titolo o con Alt+F4.
- Se viene aggiornata mentre è in uso, il programma resta quello avviato ma i suoi file sono quelli nuovi.
- Mancano le associazioni tra file e applicazioni e l'avvio di quelle non installate.
- Al massimo 19 applicazioni insieme, e una sola finestra per scegliere un file.
