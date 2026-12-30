# 0363 — Servizi scritti da chi sviluppa applicazioni

- **Stato:** Da rivedere: scelta fatta per delega notturna del 30 dicembre 2026
- **Data:** 31 dicembre 2026
- **Approvata da:** In attesa del responsabile del progetto
- **Riferimenti:** specifica, «NOVA SDK e documentazione ufficiale»; decisioni [0060](0060-formato-dei-pacchetti.md), [0063](0063-gestore-delle-applicazioni.md) e [0222](0222-kit-per-le-applicazioni.md)

## Contesto

La specifica vuole che il kit serva a creare applicazioni **e servizi**. Finora un pacchetto poteva richiederne un altro, ma ne riceveva solo i file: due programmi installati non potevano parlarsi in alcun modo.

## Alternative

| Tema | Scelta | Altre possibilità |
|---|---|---|
| Che cos'è un servizio | **Un pacchetto con `tipo = servizio`**, firmato, isolato e con permessi propri come ogni applicazione | Un programma in più dentro a un'applicazione: non servirebbe a più pacchetti, e avrebbe i permessi di quella |
| Quando gira | **Dalla prima all'ultima applicazione che lo richiede** | Sempre, dall'ingresso dell'utente: occuperebbe memoria senza che nessuno lo sappia. Va deciso a parte, con un modo di vederlo e spegnerlo |
| Chi può usarlo | **Solo chi lo scrive in `richiede`**, quindi si vede prima di installare | Chiunque, cercandolo per nome: ogni applicazione potrebbe provare tutti i servizi presenti |
| Chi dice al servizio con chi parla | **Il gestore delle applicazioni**, che ha controllato la firma | L'applicazione stessa, che potrebbe mentire |
| Che cosa si scambiano | **Domande e risposte di byte**, fino a 64 KiB. Il significato lo decide chi scrive il servizio | Un linguaggio per descrivere le interfacce, con codice generato: utile con altri linguaggi di programmazione, prematuro adesso |

## Decisione

- Il gestore avvia il servizio quando si apre la prima applicazione che lo richiede. Ne esiste uno solo per sessione, con una propria cartella `/dati`.
- Consegna un canale all'applicazione e l'altro capo al servizio, insieme all'identificativo di chi chiede.
- Dopo l'ultima chiude l'ingresso. Il servizio finisce da solo, e ha 5 secondi per concludere ciò che stava scrivendo: poi viene fermato.
- Un servizio può richiederne altri. Se due si richiedono a vicenda, l'avvio è rifiutato.
- Non ha una finestra, non può leggerne né aprirne, e non si apre dalla scrivania. Vale solo per programmi di NOVA OS, non per quelli per Linux.
- Nel kit: `nova_app::service`, con `connect`, `Service::ask` e `serve`, e due modelli, `servizio` e `cliente`. `nova-app` passa alla 0.4.0.

## Conseguenze

- **Un servizio con un permesso può prestarlo**: se ha la rete, un'applicazione che non l'ha può chiedergli di usarla. Per questo il servizio sa sempre chi chiede, la dipendenza è scritta nel manifesto, e la guida lo dice a chi sviluppa.
- I permessi di un servizio si concedono nelle Impostazioni: senza una finestra non può comparire la domanda.
- Se si interrompe, le applicazioni aperte lo perdono finché non si riaprono, come accade con i servizi del sistema.
- Conta tra le applicazioni aperte insieme, che restano al massimo 19.
- Serve una domanda alla volta. Una lunga fa attendere gli altri.

## Verifica

- Su Linux: manifesto, divisione dei messaggi, messaggi errati e troppo lunghi, applicazione che distingue i servizi tra ciò che richiede, prove dei due modelli.
- In QEMU, scenario `kit`: i due modelli compilati, firmati e installati con il solo kit. Il servizio non si apre da solo, parte con l'applicazione, resta uno con due applicazioni aperte, risponde, e finisce dopo l'ultima. Riaprendola ne parte uno nuovo.
