# 0381 — NOVA Assistant esegue solo ciò che scrive l'utente

- **Stato:** Da rivedere: scelte di dettaglio della terza tappa di un piano approvato il 30 dicembre 2026
- **Data:** 30 dicembre 2026
- **Approvata da:** Il piano dal responsabile del progetto, che la sera del 30 dicembre ha chiesto di proseguire con le opzioni consigliate; nome e dettagli sono in attesa
- **Riferimenti:** specifica, REV5, capitoli 1 e 4 (NOVA Assistant); REV15, voce R-04; [modello locale](0342-ai-locale.md); [permessi e contesto](0380-permessi-e-contesto-dell-ai.md)

## Contesto

La specifica chiede un assistente in linguaggio naturale per comandi, ricerca di file, apertura di applicazioni e impostazioni, e spiegazioni. I modelli che stanno in pochi gigabyte sbagliano spesso, e un testo letto da un documento può contenere ordini. Ciò che scrive un modello non può quindi decidere che cosa succede nel computer.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi riconosce i comandi | **Regole fisse, sul testo dell'utente** | Stesso testo, stesso effetto; funzionano subito, anche ad AI spenta e senza modello |
| | Il modello, che sceglie un'operazione da un elenco | Più libertà nelle parole, ma un errore o un documento ostile farebbero partire qualcosa |
| Risposte del modello | **Al massimo fanno comparire un pulsante, e solo per ciò che esiste** | Decide l'utente, con un'etichetta scritta da NOVA OS |
| | Solo testo | L'utente dovrebbe cercare da sé ciò che gli è stato indicato |
| Chi apre | **La scrivania, come se la scelta fosse fatta lì** | Stesse domande sui permessi, e la finestra arriva davanti |
| | Il gestore delle applicazioni, direttamente | Una finestra già aperta resterebbe dietro |
| Servizio dell'AI | **Uno solo, condiviso dalle finestre** | Una revoca vale ovunque, e il modello sta in memoria una volta |
| | Uno per finestra | Le scelte si aggiornerebbero solo riaprendo, e la memoria raddoppierebbe |
| Nome | **NOVA Assistant** | È quello della specifica, che la REV15 conserva fino a una scelta esplicita |

## Decisione

- L'assistente sa fare tre cose: aprire un'applicazione, aprire una pagina delle Impostazioni, cercare tra i documenti in RustyFiles. Nessuna cambia o cancella qualcosa.
- Un comando seguito da altro non si esegue a metà: «Apri RustyFiles e cancella tutto» non apre nulla, e la finestra dice che cosa non ha trovato.
- Tutto il resto è una domanda per il modello. Se è spento, la finestra lo dice e propone comunque la pagina delle Impostazioni di cui parla la domanda.
- Prima della domanda, il modello riceve una riga su dove si trova in NOVA OS ciò che si cerca. Viene dall'indice delle Impostazioni e dalle descrizioni delle applicazioni, non dai dati dell'utente.
- Il gestore delle applicazioni accetta da questa finestra solo quelle tre richieste. RustyShot resta escluso, perché vede lo schermo.
- Accendere, scegliere il modello e dare permessi si può solo dalle Impostazioni: il servizio rifiuta le stesse richieste se arrivano dall'assistente.
- Una finestra non vede domande e risposte di un'altra, e non può fermarle. Mentre il modello risponde a una, l'altra riceve un avviso.
- Il servizio finisce quando si chiude l'ultima finestra che lo usa.

## Conseguenze

- Le frasi riconosciute sono quelle previste, in italiano. Le altre diventano domande.
- L'assistente non sa se una ricerca ha trovato qualcosa: l'esito lo mostra RustyFiles.
- Le richieste restano visibili solo finché la finestra è aperta. Il modello ricorda quelle precedenti solo con il permesso «Domande precedenti».

## Verifica

Su Linux: frasi diverse per lo stesso comando; frasi che nominano un'applicazione senza chiedere di aprirla; risposte assurde del modello, con comandi, istruzioni in JSON e ordini di cancellare, da cui non parte nulla; finestre che non vedono le risposte delle altre.

In QEMU, scenario `assistente`: comandi ad AI spenta, ricerca di un documento, accensione dalla pagina aperta dall'assistente, una domanda con i documenti permessi, e lo spegnimento che vale subito nella finestra già aperta.
