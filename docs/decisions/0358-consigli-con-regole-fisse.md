# 0358 — Consigli su risorse e sicurezza con regole fisse

- **Stato:** Da rivedere dal responsabile del progetto
- **Data:** 31 dicembre 2026
- **Riferimenti:** specifica, Fase 17; [RustyMonitor](0154-rustymonitor.md), [RustySecurity](0243-rustysecurity.md)

## Contesto

La Fase 17 chiede consigli su risorse e sicurezza. RustyMonitor e RustySecurity mostrano già i numeri e il registro, ma chi li guarda deve sapere da solo che cosa vuol dire. Va deciso chi produce il consiglio, dove compare e che cosa può fare.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Un modello linguistico legge misure e registro | Testi più ricchi | Serve un modello, può inventare, e il registro contiene i nomi di tutti |
| Un servizio sempre acceso, con notifiche | Avvisa da solo | Misura di continuo, e un avviso sbagliato disturba |
| **Regole fisse, nelle finestre che hanno già i dati** | Stesso risultato con gli stessi numeri, funziona senza AI, nessun permesso nuovo | Va aperta la finestra |

## Decisione

- Le regole stanno in `intelligence/nova-advisor`, senza dipendenze, senza accesso al sistema e senza codice non sicuro. Riceve numeri e restituisce testo.
- Ogni consiglio ha un titolo, che cosa si può fare e **i numeri da cui viene**.
- **Un consiglio non cambia nulla.** Al massimo porta all'applicazione o alle righe del registro di cui parla; fermare un'applicazione chiede ancora conferma.
- Contano solo le situazioni che durano: un minuto per il processore, due per la memoria che cresce. Dopo una sospensione si ricomincia.
- Del registro si guardano gli ultimi sette giorni, e solo dopo che un amministratore lo ha aperto con la password. Se si chiude, si dimentica anche ciò che conteneva.
- Ciò che l'utente non può risolvere, come Secure Boot spento finché NOVA OS non è firmato, resta tra le protezioni e non diventa un consiglio: un avviso che non si può togliere si impara a ignorare.

| Dove | Quando |
|---|---|
| RustyMonitor | Memoria scarsa o quasi piena |
| RustyMonitor | Un'applicazione occupa almeno l'80% di un processore per quasi tutto l'ultimo minuto |
| RustyMonitor | Tutto il computer è occupato al 90% per un minuto, e non per una sola applicazione |
| RustyMonitor | La memoria di un'applicazione cresce senza pause per due minuti, di almeno un quarto e 64 MB |
| RustySecurity | Il firewall non risponde; una versione è pronta o non è riuscita ad avviarsi |
| RustySecurity | Cinque password sbagliate in un'ora per lo stesso utente |
| RustySecurity | Un servizio interrotto tre volte in un giorno; file del sistema rovinati |
| RustySecurity | Una versione o un'applicazione rifiutata per la firma |

## Fermare davvero

Il consiglio più comune porta a «Ferma…», e la prova in QEMU ha mostrato che non bastava: fermato RustyTerminal, il comando senza fine continuava a occupare il processore, anche dopo l'uscita dell'utente.

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Ogni applicazione ferma i propri programmi | Nessun cambiamento al kernel | Un'applicazione bloccata non può farlo |
| Fermare sempre anche i discendenti | Una regola sola | Cambia `kill` per la shell e per i programmi Linux |
| **Il gestore delle applicazioni lo chiede al kernel** | Vale per ogni applicazione, anche bloccata | Il kernel ricorda chi ha avviato chi |

Le regole sono in [Processi](../kernel/processi.md).

## Conseguenze

- RustyMonitor misura ogni due secondi. Prima ogni immagine mostrata faceva ripartire subito la misura, e la finestra occupava da sola un processore.
- Le soglie sono una prima scelta: vanno riviste con l'uso su computer veri.
- Chi non apre le due finestre non vede consigli. Resta la notifica della memoria quasi piena, che c'era già.
- Una regola nuova va aggiunta al crate con la sua prova.

## Verifica

Le regole si provano su Linux, comprese le misure mancanti e l'orologio corretto a metà. In QEMU, scenario `consigli`: un comando senza fine occupa un processore, RustyMonitor lo nota e l'utente ferma il terminale. Scenario `rustysecurity`: cinque password sbagliate nel registro diventano un consiglio che porta alle righe giuste.
