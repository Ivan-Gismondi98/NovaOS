# 0283 — Nomi cifrati

- **Stato:** Da rivedere: scelta fatta per delega notturna del 29 dicembre 2026
- **Data:** 29 dicembre 2026
- **Approvata da:** In attesa del responsabile del progetto
- **Riferimenti:** decisioni [0035](0035-collocazione-della-rete.md) e [0121](0121-firewall.md); [servizio di rete](../network/servizio-di-rete.md); RFC 7858, RFC 8310, RFC 8467

## Contesto

Prima di collegarsi a un sito il computer ne chiede l'indirizzo, di solito in chiaro, al server indicato dalla rete. Chi gestisce la rete può leggere quei nomi e cambiare le risposte.

## Alternative

| Scelta | A favore | Contro |
|---|---|---|
| **DNS su TLS, RFC 7858** | Un solo messaggio in una connessione TLS: poco codice, con la libreria già presente. Il server si riconosce dal certificato | La porta 853 si riconosce, e una rete può bloccarla |
| DNS su HTTPS, RFC 8484 | Si confonde con gli altri siti, quindi è difficile bloccarlo | Porta HTTP/2 in un servizio di sistema: molto più codice che legge dati dalla rete |
| DNS su QUIC | Più rapido | Nessuna libreria presente, pochi server |
| DNSSEC | Le risposte sono firmate | Non nasconde i nomi, e pochi li firmano |

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| All'inizio | Spenti, e nessun server è suggerito | Il server vede ogni nome cercato: chi lo riceve si sceglie |
| Chi decide | Un amministratore, nella pagina Rete, con la password riscritta. Vale per tutti | È una protezione del computer, come il firewall, e si conserva insieme alle sue regole |
| Come si indica il server | Indirizzo e nome del certificato, come `9.9.9.9 dns.esempio.it` | Con il solo nome, la prima domanda uscirebbe in chiaro |
| Se il server non risponde o non si riconosce | **Nessun ritorno in chiaro**: i nomi restano senza indirizzo e la pagina dice perché | Un ripiego si provoca bloccando la connessione |
| Se il servizio si interrompe | Le domande attendono quello nuovo, al massimo 20 secondi | Un difetto non deve far uscire nomi |
| Prima di conoscere la scelta | All'avvio nessun nome si traduce finché le protezioni non sono state lette | Un programma veloce farebbe uscire un nome |
| Quando cambia la scelta | Le domande in corso si interrompono | Quelle in chiaro non devono continuare |
| Lunghezza delle domande | Un multiplo di 128 byte | Altrimenti la lunghezza aiuta a indovinare il nome |
| Chi parla con il server | Il servizio `nomi-cifrati`, separato e senza privilegi, che non sa quale programma ha fatto la domanda | Il servizio di rete resta piccolo, e TLS non entra dove passano tutti i pacchetti |
| Con la VPN | Vale lo stesso server, e la connessione passa dalla VPN | Una regola sola. Un nome interno di un'azienda può non trovarsi: è un limite |

## Conseguenze

- Le reti che chiedono di accedere da una pagina, come negli alberghi, possono non funzionare finché un amministratore non spegne i nomi cifrati.
- Se la data del computer è molto lontana da quella vera il certificato non vale, e nemmeno [l'ora dalla rete](0282-data-e-ora-dalla-rete.md) trova il proprio server. La pagina chiede di regolarla a mano.
- Se `firewall.txt` è alterato si perde anche questa scelta, come le regole: il file si conserva e i nomi tornano in chiaro.
- Restano visibili l'indirizzo del sito e, all'inizio di molte connessioni, il suo nome. Nasconderlo è un lavoro a parte.
- Reversibile: si spegne dalla pagina Rete.

## Verifica

- Su Linux, `cargo test -p nova-encrypted-names`: domande, risposte tagliate, di un'altra domanda o alterate, e sette certificati da rifiutare, senza che il server legga una domanda.
- In QEMU, `cargo nova run --scenario nomi-cifrati`: con un server che ha il certificato di un altro l'ora dalla rete non trova il proprio server; con quello giusto sì. La rete simulata registra ogni nome: nessuno è passato in chiaro.
- **Non provato** con un server vero.
