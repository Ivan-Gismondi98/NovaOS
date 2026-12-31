# Permessi delle applicazioni

Un'applicazione riceve soltanto ciò che l'utente le ha concesso. Decide il servizio `permessi`, con regole fisse: la stessa domanda ha sempre la stessa risposta. Un'AI potrà spiegare o suggerire, non concedere. Le scelte e i motivi sono nella [decisione 0030](../decisions/0030-permessi.md).

| Parte | Compito |
|---|---|
| `services/nova-permissions` | Regole, scelte degli utenti e protocollo; si prova su Linux |
| `services/nova-permission-engine` | Il servizio, unico ad avere la cartella `permessi` |
| `services/nova-permissions-client` | Accesso al servizio per la sessione |
| `userland/nova-launcher` | Legge un'applicazione e la avvia isolata, per conto del [gestore](../apps/gestore-delle-applicazioni.md) |

## Dalla dichiarazione all'avvio

```text
manifesto ── risorse richieste ──> permessi ── concesse, da chiedere, negate
                                      ^                    │
                    scelta dell'utente┘                    v
                                              avvio con le sole risorse concesse
```

1. La sessione legge il manifesto e chiede che cosa è concesso.
2. Se manca una scelta, la chiede all'utente e la registra.
3. Avvia l'applicazione consegnandole solo le risorse concesse.

**Una risorsa non concessa non è vietata da un controllo: l'applicazione non ne ha l'handle, quindi non la raggiunge in alcun modo.** Non riceve nemmeno variabili o altre cartelle della sessione. I soli servizi che raggiunge sono quello dei [segreti](segreti.md), dove trova soltanto i propri, quello [audio](../audio/servizio-audio.md), per riprodurre e con il permesso registrare, quello delle [finestre](../display/finestre.md#appunti-e-immagini-dello-schermo), che mostra lo schermo e gli appunti solo a chi ha il permesso, e quello della [rete](../network/servizio-di-rete.md), se ha il permesso.

Un'applicazione ha 8 MiB di memoria e, insieme ai programmi che avvia, al massimo 64 thread. I programmi per Linux che chiedono più memoria nel manifesto ne ricevono 112. Lo stesso vale per le applicazioni con un [motore isolato](../browser/nova-browser.md), che hanno anche, per il motore, altri 768 MiB. Quanti che ne usi, non rallenta le altre più di quanto farebbe con uno solo.

## Applicazione sul disco

Una cartella con il nome dell'applicazione, che contiene `programma` e `applicazione.txt`:

```text
identificativo = editor
nome = Editor di testo
versione = 1.0.0
editore = Esempio
permesso = documenti: Aprire i tuoi file
permesso = rete: Controllare gli aggiornamenti
```

Le altre chiavi sono in [Pacchetti](../apps/pacchetti.md#manifesto). L'identificativo coincide con il nome della cartella. Il motivo è obbligatorio, perché l'utente lo leggerà. Il manifesto non può indicare il profilo e non concede nulla.

L'applicazione vede `/dati`, una cartella soltanto sua per ogni utente, `/documenti` se concessi, anche in sola lettura, e i [propri file](../apps/gestore-delle-applicazioni.md#che-cosa-vede-unapplicazione).

## Profili

Il profilo dipende da dove si trova l'applicazione, non da ciò che dichiara.

| Profilo | Per chi |
|---|---|
| Sistema | Parti di NOVA OS |
| Standard | Applicazioni installate in `/programmi/applicazioni`, firmate, che gli utenti non possono modificare |
| Ristretto | Tutte le altre, per esempio quelle scaricate |

| Risorsa | Sistema | Standard | Ristretto |
|---|---|---|---|
| `notifiche`, `gpu` | Automatica | Automatica | Da chiedere |
| `rete` | Automatica | Da chiedere | Da chiedere |
| `rete-locale` | Automatica | Da chiedere | A ogni sessione |
| `intelligenza` | Da chiedere | Da chiedere | A ogni sessione |
| `dischi-esterni` | Automatica | Da chiedere | A ogni sessione |
| `dispositivi-usb` | Automatica | A ogni sessione | Mai |
| `secondo-piano` | Automatica | Da chiedere | Mai |
| `documenti`, `modifica-documenti`, `microfono`, `fotocamera`, `appunti`, `posizione`, `connessioni-in-ingresso` | Da chiedere | Da chiedere | A ogni sessione |
| `schermo` | A ogni sessione | A ogni sessione | A ogni sessione |
| `credenziali` | A ogni sessione | A ogni sessione | Mai |

Una risorsa automatica va comunque dichiarata, e l'utente la può negare. `connessioni-in-ingresso` permette ad altri computer di raggiungere l'applicazione, in una rete indicata come privata, e `rete-locale` di raggiungere router, stampanti e altri dispositivi vicini: valgono solo insieme a `rete`. `intelligenza` permette di fare domande al [modello locale](../ai/ai-locale.md), senza i dati dell'utente.

## Scelte

- Valgono per un utente, un profilo, un'applicazione e una risorsa. Un'applicazione scaricata non eredita ciò che è stato concesso a una installata con lo stesso nome.
- Durano per la sessione oppure per sempre, dove la regola lo permette. Un rifiuto si può sempre rendere permanente. L'ospite sceglie solo per la sessione.
- L'utente può vederle e ritirarle. Il ritiro vale dall'avvio successivo.
- Ogni scelta finisce nel [registro delle operazioni](registro-delle-operazioni.md), per esempio `consenti-documenti editor riuscita`.

Quelle permanenti sono in `permessi/scelte.txt`, 512 al massimo per utente. Un file alterato viene messo da parte e si riparte senza scelte: le domande si ripetono, ma nessuno ottiene qualcosa in più.

Il servizio conserva anche le regole del [firewall](../network/servizio-di-rete.md#firewall), in `permessi/firewall.txt`. Se quel file è alterato restano i permessi, e ogni rete torna pubblica.

## Domanda all'utente

La [scrivania](../apps/scrivania.md#permessi-al-primo-avvio) chiede ciò che manca prima di avviare un'applicazione. Il gestore delle applicazioni valuta e registra le risposte: l'applicazione non è ancora partita, quindi non può vedere né influenzare la domanda. Un'applicazione avviata in un altro modo parte senza i permessi non ancora scelti.

## Prove

Su Linux: ogni risorsa ha una sola risposta, un profilo più isolato non è mai più permissivo, utenti e applicazioni separati, limiti, file e messaggi alterati, manifesti errati.

In QEMU:

- scenario `permessi`: un'applicazione viene avviata sette volte, senza documenti, in sola lettura e con il diritto di modificarli, e ogni volta tenta anche ciò che non le spetta. Una volta può usare soltanto Internet, una anche la rete locale, e una accettare connessioni. Riproduce sempre un suono, ma una volta sola può usare il microfono. La seconda sessione ritrova solo le scelte permanenti. Linux controlla documenti, scelte e registro;
- scenario `riservatezza`: un'applicazione legge [appunti e schermo](../display/finestre.md#appunti-e-immagini-dello-schermo) solo dopo la scelta dell'utente, anche se il servizio grafico si interrompe e riparte;
- scenario `primo-avvio`: due utenti rispondono alle domande della scrivania. Sul disco restano solo le scelte permanenti di ognuno;
- scenario `sistema`: un file delle scelte alterato viene messo da parte.

## Limiti attuali

- **Oggi si applicano solo i permessi su documenti, rete, microfono, schermo e appunti.** Le altre risorse non esistono ancora: ognuna rispetterà la risposta quando arriverà.
- La scrivania chiede solo prima dell'avvio. Un'applicazione già aperta non può far comparire una domanda.
- La sessione è fidata: i programmi che avvia senza `nova-launcher` ricevono le sue cartelle.
- Un permesso ritirato non si toglie a un'applicazione già avviata, tranne il microfono se la sessione lo chiede al servizio audio.
- I documenti sono una sola cartella: manca la scelta del singolo file.
- Un amministratore non può ancora imporre regole a tutti gli utenti.
