# 0337 — I programmi per Linux possono chiudere i propri processi in un recinto

- **Stato:** Da rivedere: scelte di dettaglio della seconda tappa di un piano approvato il 30 dicembre 2026
- **Data:** 30 dicembre 2026
- **Approvata da:** Il piano dal responsabile del progetto; i dettagli sono in attesa
- **Riferimenti:** [rinuncia ai permessi](0336-rinuncia-ai-permessi.md), [programmi per Linux](0067-programmi-linux.md), [programmi che collaborano](0323-programmi-che-collaborano.md)

## Contesto

Chromium, e con lui VSCodium, legge ogni pagina in un processo senza permessi. Su Linux lo prepara con quattro strumenti: spazi separati per utenti, processi e rete (`clone` e `unshare`), una radice vuota (`chroot`), la rinuncia ai privilegi (`capset`) e un filtro sulle chiamate (`seccomp`). In NOVA OS mancavano, e VSCodium partiva con la protezione spenta.

Il kernel di NOVA OS ora ha un [recinto](0336-rinuncia-ai-permessi.md), che non conosce Linux. Serve chi traduca le richieste di Linux in quel recinto.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Come ottenere la protezione | **Tradurre i passi di Linux** | I programmi restano quelli ufficiali, senza modifiche |
| | Rispondere «fatto» senza fare nulla | Il programma crederebbe di essere protetto. Escluso |
| Quando si chiude il recinto del kernel | **Quando un processo che ha già perso cartelle e rete aggiunge un filtro** | È il momento in cui il programma dichiara di aver finito di prepararsi |
| | A ogni filtro | I processi della rete e del suono usano un filtro, ma hanno bisogno di file |
| Filtro del programma | **Eseguito davvero dal traduttore, su ogni chiamata** | Il programma vede gli errori che ha scelto, e un filtro errato si scopre |
| | Ignorato, perché basta il recinto | Chi non è nel recinto non avrebbe alcuna limitazione |
| Numeri dei processi | **Ogni processo isolato ne riceve una parte propria** | Chi è chiuso non può chiederli a nessuno, e due processi non hanno mai lo stesso |

## Decisione

- `clone` e `unshare` accettano utenti, processi e rete propri. Il primo processo si vede con il numero 1. Un processo isolato non riceve il terminale, e i segnali che invia fuori non arrivano. Senza rete propria significa senza il canale verso il servizio di rete.
- `chroot` vale solo verso la cartella vuota che usa Chromium, `/proc/self/fdinfo/`. Il processo perde davvero tutti i canali verso cartelle, finestre, audio e terminale. Un file già aperto resta leggibile: il traduttore ne tiene il contenuto.
- `capset` toglie privilegi e non li restituisce. Non corrispondono ad alcun permesso di NOVA OS.
- `seccomp` legge ed esegue il filtro del programma. Le risposte ammesse sono: consentire, dare un errore, avvisare il programma con `SIGSYS`, terminarlo. Ogni altra termina il processo.
- Se il processo non ha più cartelle né rete, prima di accettare il filtro il traduttore chiede il recinto al kernel. Se il kernel rifiuta, la richiesta del programma fallisce, e Chromium si ferma.
- Un processo con un filtro, o senza cartelle, non può avviare altri programmi: non riceverebbero il filtro.
- Chi invia un file a un processo che non può riaprirlo ne invia il contenuto, in memoria che nessuno può più cambiare. La memoria aperta in sola lettura resta tale anche per chi la riceve.
- VSCodium parte senza `--no-sandbox` e senza `--no-zygote`.

## Conseguenze

- **La difesa è il kernel, non il filtro.** Chi prende il controllo di una pagina può scavalcare il traduttore, che sta nello stesso processo, e con lui il filtro. Trova il recinto del kernel: niente file, rete, finestre, programmi nuovi.
- **I processi che non perdono le cartelle hanno solo il filtro.** Sono quelli per la grafica, la rete e il suono, che non leggono pagine. Per loro la protezione è più debole che su Linux; restano chiusi nell'applicazione come prima.
- Un processo chiuso può ancora parlare con il resto dell'applicazione. Un difetto nel processo principale del programma non è coperto, come su Linux.
- La copia del contenuto di un file inviato vale nel momento dell'invio: i cambiamenti successivi non si vedono.
- La memoria condivisa con un processo chiuso resta condivisa.
- Una pagina non può scoprire quali processi ha l'applicazione, ma il suo numero vero è noto a chi riceve i suoi messaggi, come su Linux.
- Nessuna dipendenza nuova. Il programma di prova usa l'elenco delle chiamate del kernel.

## Verifica

Su Linux: il filtro, con programmi errati, salti fuori dal testo e ogni operazione ammessa; e lo stesso programma di prova, che confronta il comportamento con quello di un kernel Linux vero.

In QEMU:

- `linux`: un processo isolato segue gli stessi passi di Chromium, poi una pagina ostile tenta di aprire file e connessioni, di avviare processi e programmi, e infine chiama direttamente il kernel di NOVA OS, saltando il traduttore, con ogni chiamata esclusa e 2048 numeri di handle. Ogni tentativo è rifiutato. File e memoria ricevuti funzionano;
- `codium`: VSCodium ufficiale con la protezione accesa apre una cartella, modifica un file, lo salva e avvia una shell.
