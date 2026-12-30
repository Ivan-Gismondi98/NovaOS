# 0342 — Un modello linguistico locale, in un programma senza permessi

- **Stato:** Da rivedere: scelte di dettaglio della prima tappa di un piano approvato il 30 dicembre 2026
- **Data:** 30 dicembre 2026
- **Approvata da:** Il piano dal responsabile del progetto, con Candle e Qwen3 1.7B per lo sviluppo; i dettagli sono in attesa
- **Riferimenti:** specifica, Fase 17; [rinuncia ai permessi](0336-rinuncia-ai-permessi.md), [voce naturale](0275-voce-naturale.md), [archivio di questo computer](0315-archivio-di-questo-computer.md)

## Contesto

La Fase 17 chiede un'intelligenza artificiale facoltativa: spenta finché l'utente non la accende, sul computer, senza accesso al kernel né ai dati. Il sistema deve funzionare allo stesso modo senza.

Un modello linguistico è un file molto grande scritto da altri, letto da librerie numerose. Va trattato come contenuto non fidato.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Motore | **Candle 0.11.1** | Rust, licenze permissive, legge il formato GGUF e non chiede codice C |
| | llama.cpp | Più veloce e completo, ma in C++ |
| Dove gira il modello | **In un programma a parte, che rinuncia a tutto prima di rispondere** | Un difetto delle librerie non raggiunge file, rete o altri programmi |
| | Nel servizio | Avrebbe anche le scelte dell'utente e l'elenco dei modelli |
| Quando parte il servizio | **Con le Impostazioni, che oggi sono le sole a usarlo** | Con l'AI spenta non c'è alcun programma in più, né memoria riservata |
| | All'accesso | Occuperebbe limiti comuni per chi non la usa |
| Come si installa un modello | **Un pacchetto firmato di tipo `modello`** | Installazione, controllo della firma e rimozione sono quelli delle applicazioni |
| | Un file scelto dall'utente | Nessuno ne garantirebbe la provenienza |
| Codice del modello | **Scritto qui, sopra i calcoli di Candle** | La versione già pronta tiene i pesi compressi e anche quelli espansi: 5,1 GB invece di 2,3 |

## Decisione

- La pagina «Intelligenza artificiale» delle Impostazioni accende e spegne l'AI, sceglie il modello e fa una domanda di prova. All'inizio è spenta.
- `nova-intelligence` è il servizio. Vede i modelli installati, in sola lettura, e una cartella con la scelta dell'utente. Non riceve rete né documenti. Finisce con le Impostazioni.
- `nova-model-runner` esegue il modello. Riceve solo la cartella del modello e due canali con il servizio. Dopo averlo letto chiede al kernel il recinto, poi **prova** ad aprire un file, crearne uno, usare la rete e avviare un programma. Se un tentativo riesce, si rifiuta di rispondere.
- Il modello parte alla prima domanda. Lascia la memoria dopo due minuti senza domande, quando l'AI si spegne o quando si chiudono le Impostazioni.
- La memoria si riserva prima di cominciare: due volte e un quarto i pesi, più 512 MiB. Per Qwen3 1.7B sono 3 GB. Se manca, la pagina lo dice e il resto del sistema non ne risente.
- Un pacchetto `modello` contiene soltanto `modello.gguf`, `vocabolario.json` e `licenza.txt`, senza programmi né permessi. Come i caratteri, vale solo con la firma del progetto.
- Domande e risposte non si scrivono nel registro e non si conservano. I segni con cui il modello separa i turni, se compaiono nella domanda, sono testo qualunque.
- Il programma del modello richiede un processore con AVX2, come la voce naturale. Senza, la pagina lo spiega.

## Conseguenze

- Funzionano solo i modelli della famiglia Qwen3 in formato GGUF. Per altri serve nuovo codice.
- Il modello risponde a una domanda alla volta e non ricorda le precedenti. L'assistente è un'altra tappa.
- Un modello può dare risposte false: la pagina lo dice sotto ogni risposta.
- Il testo prodotto si mostra come testo semplice, e non viene mai eseguito.
- Alcune librerie nuove, tutte permissive: [elenco](../../LICENSES/modelli-linguistici.md).
- **Decisioni aperte:** il modello definitivo, dopo un confronto in italiano, e la fonte da cui lo scaricherà chi usa NOVA OS.

## Verifica

Su Linux, con 4 processori virtuali, Qwen3 1.7B a 4 bit: 14-15 parti di parola al secondo, prima parola dopo 1-2,7 secondi. La memoria è di 2,3 GB con otto domande comuni, e di 2,5 GB con la domanda più lunga ammessa. La prima versione ne usava 2,5 e 3,2: ora la domanda si legge 128 parti alla volta, la conversazione riserva solo ciò che le serve, e una parte dei pesi si calcola senza copia riordinata. In cambio la prima parola attende circa un terzo in più.

Le stesse otto domande in italiano, sullo stesso computer con le istruzioni di un processore comune (AVX2):

| Modello | File | Memoria | Parti al secondo | Risposte del tutto giuste |
|---|---:|---:|---:|---:|
| Qwen3 0.6B | 0,4 GB | 1,0 GB | 32-37 | 1 su 8 |
| Qwen3 1.7B | 1,1 GB | 2,3 GB | 14-15 | 3 su 8 |
| Qwen3 4B | 2,5 GB | 5,7 GB | 7 | 7 su 8 |

Le righe di Qwen3 0.6B e 4B sono misurate prima della riduzione della memoria. Sono poche domande: servono a farsi un'idea, non a misurare la qualità.

In QEMU, scenario `intelligenza`, con un modello minuscolo che sa dire una sola frase: accensione, scelta, domanda, isolamento verificato dal programma stesso, risposta senza scheda di rete, spegnimento e memoria restituita.

In una prova a mano, in QEMU con il processore emulato e 8 GB, Qwen3 1.7B ha rinunciato ai permessi, ha risposto «La capitale della Francia è Parigi.» senza scheda di rete e dopo due minuti ha lasciato la memoria. La velocità dentro NOVA OS non è ancora misurata: serve un computer con KVM.
