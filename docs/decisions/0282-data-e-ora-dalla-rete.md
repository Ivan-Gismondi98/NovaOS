# 0282 — Data e ora dalla rete

- **Stato:** Da rivedere: scelta fatta per delega notturna del 29 dicembre 2026
- **Data:** 29 dicembre 2026
- **Approvata da:** In attesa del responsabile del progetto
- **Riferimenti:** completa la decisione [0177](0177-data-e-ora.md); [connessioni cifrate](../network/connessioni-cifrate.md); RFC 5905, RFC 8915, RFC 5297

## Contesto

L'orologio di un computer sbaglia di qualche secondo al giorno, e con la batteria scarica riparte da una data lontana. Con una data sbagliata i certificati sembrano scaduti o non ancora validi, le copie di sicurezza scadono prima del tempo e i permessi a tempo valgono troppo. Chi può falsificare l'ora può quindi far accettare un certificato vecchio.

La rete non è fidata: chi controlla il Wi-Fi vede e cambia tutto ciò che non è cifrato o firmato.

## Alternative

| Scelta | A favore | Contro |
|---|---|---|
| SNTP con controlli: risposta attesa, salto massimo, più server | Funziona con ogni server | Le risposte non sono firmate. Chi sta lungo il percorso le riscrive tutte, e i controlli non se ne accorgono |
| **NTS: chiavi concordate con TLS 1.3, poi ogni risposta è firmata** | Nessuno può cambiare l'ora lungo il percorso. Il computer riconosce il server dal certificato | Pochi server la offrono. Serve una data già abbastanza giusta per verificare il certificato |
| L'ora letta dalle risposte HTTPS | Nessun protocollo nuovo | Non è fatta per questo, è precisa al secondo e ogni sito può mentire |
| Un programma completo, `ntpd-rs` | Mantenuto, con NTS | Richiede chiamate di Linux e un accesso diretto all'orologio, che qui ha un solo servizio |

Per la cifratura si è scelto `aes-siv` di RustCrypto, il solo algoritmo obbligatorio di NTS. Le altre librerie arrivano già da `nova-tls`.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Protocollo | Solo NTS. **Nessun ritorno a NTP senza firma**, neanche se il server non risponde | Un ripiego si provoca bloccando la connessione cifrata |
| All'inizio | Spenta, e nessun server è suggerito | Il server vede l'indirizzo del computer: chi lo riceve si sceglie |
| Chi decide | Un amministratore, con la password riscritta. Da uno a tre server, per nome | Vale per tutti gli utenti. Un indirizzo numerico non si può verificare con un certificato |
| Più server | Più della metà di quelli scelti deve dire la stessa ora, entro 2 secondi | Con tre, uno può sbagliare o mentire |
| Salto massimo | 24 ore in totale. Oltre, l'ora non si usa e la pagina spiega perché. Il conto riparte quando un amministratore riconferma il server o regola la data | Un server compromesso non può portare il computer in un altro anno, neanche a piccoli passi |
| Precisione | Un secondo: sotto non si corregge | È la precisione della data nel kernel |
| Quando | All'avvio, poi ogni quattro ore. Senza risposta riprova dopo 10 secondi, poi il doppio, fino a un'ora | Il computer non aspetta mai la rete per partire |
| Riservatezza | Chiavi nuove ogni volta, e la domanda non contiene l'ora né altri dati del computer | Due domande non si possono collegare tra loro |
| Chi parla con la rete | Il servizio `ora-di-rete`, separato e senza privilegi. Può solo **proporre** un'ora a `orologio`, che ricontrolla e corregge | Un difetto nel codice che legge la rete non dà il controllo della data |
| File alterato | `rete.txt` illeggibile diventa `rete.alterato`, e nessun server viene contattato | Nel dubbio si resta spenti |
| Autorità in più | File DER nella cartella `autorita` del volume di sistema, che nessun programma può scrivere | Una rete aziendale può avere la propria. Serve anche alle prove |

L'orologio del computer resta com'è, come nella decisione 0177: cambia solo la correzione.

## Conseguenze

- Se la data del computer è così lontana da rendere non valido il certificato, la rete non può aggiustarla. La pagina chiede di regolarla a mano.
- Un server NTS può ritardare le risposte, o chi sta lungo il percorso può farlo: l'errore è al massimo metà del viaggio, che non può superare 3 secondi.
- Le reti che bloccano le porte 4460 TCP o 123 UDP impediscono la correzione, e la data resta quella che c'era.
- Il gestore ammette 24 servizi invece di 15: il nuovo era il sedicesimo.
- Reversibile: si toglie il servizio, e la correzione salvata continua a valere.

## Verifica

- Su Linux, `cargo test -p nova-nts`: esempi degli standard, un server scritto a parte, risposte cambiate, ripetute, senza firma e di un'altra domanda. `cargo test -p nova-clock-protocol`: accordo tra server, salto massimo e file.
- In QEMU, `cargo nova run --scenario ora-di-rete`: server assente, certificato sbagliato, risposta cambiata lungo il percorso, salto di 30 giorni, e infine l'ora giusta.
- **Non provato** con un server NTS vero.
