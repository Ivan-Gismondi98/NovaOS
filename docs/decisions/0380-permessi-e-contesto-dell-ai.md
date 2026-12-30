# 0380 — L'AI legge solo ciò che l'utente permette, e per il tempo che sceglie

- **Stato:** Da rivedere: scelte di dettaglio della seconda tappa di un piano approvato il 30 dicembre 2026
- **Data:** 30 dicembre 2026
- **Approvata da:** Il piano dal responsabile del progetto, che la sera del 30 dicembre ha chiesto di proseguire con le opzioni consigliate; i dettagli sono in attesa
- **Riferimenti:** specifica, REV5, capitoli 1 e 4 (NOVA Intelligence Core, NOVA Context Engine, NOVA AI Privacy & Permissions); [modello locale](0342-ai-locale.md)

## Contesto

Un modello piccolo risponde bene se gli si danno i dati, e inventa se non li ha. I dati utili, però, sono dell'utente: documenti, applicazioni aperte, domande già fatte. La specifica chiede che ogni accesso sia autorizzato e revocabile, che la memoria dell'AI si possa vedere e cancellare, e che le password restino escluse.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi legge i dati | **Il servizio, secondo regole fisse. Il modello riceve solo testo** | Il modello può sbagliare o essere ingannato: non deve poter aprire nulla |
| | Il modello, che chiede ciò che gli serve | Un documento con ordini nascosti potrebbe fargliene aprire altri |
| Quando si chiede | **Prima, nelle Impostazioni, una fonte alla volta e per un tempo scelto** | Una scelta tranquilla, che si rivede e si toglie nello stesso posto |
| | A ogni domanda | Dopo poche volte si accetta senza leggere |
| Quali documenti | **Quello nominato nella domanda, e per il resto solo i nomi** | Si capisce sempre perché un documento è stato letto |
| | Una ricerca automatica nel testo di tutti | Porterebbe nel modello dati che l'utente non si aspetta |
| Memoria delle domande | **Spenta finché non la si permette, con al massimo 20 domande** | La specifica la vuole facoltativa, visibile e cancellabile |

## Decisione

- Le fonti sono tre: stato del computer, documenti, domande precedenti. All'inizio sono tutte vietate.
- Un permesso vale un'ora, un giorno o finché non si toglie. Scade anche se l'orologio torna indietro.
- Una revoca vale subito: se una risposta sta usando quei dati, si ferma. Vale anche se il disco è pieno, ma in quel caso la pagina avvisa che la scelta non è stata conservata.
- Sotto ogni risposta la pagina dice che cosa è stato letto, con il nome del documento.
- Le domande si ricordano solo con il permesso. L'utente le vede, ne cancella una o tutte, anche ad AI spenta. Il servizio elimina il file e controlla che non ci sia più.
- Al modello arrivano al massimo 2400 byte di dati, tra una premessa e una conclusione che li dichiarano informazioni e non ordini. I segni con cui il modello separa i turni diventano testo qualunque. Se lo spazio non basta si accorciano i dati, mai la domanda.
- Il servizio vede i documenti in sola lettura. Al gestore delle applicazioni può chiedere solo misure: non può avviare né fermare nulla.
- Restano fuori i nomi nascosti, tra cui il cestino, i collegamenti e i dati delle applicazioni. RustyVault è tra questi: il servizio non ne riceve la cartella.

## Conseguenze

- Il divieto sulle fonti è applicato dal servizio, non dal kernel: il servizio ha già la cartella dei documenti, in sola lettura, anche quando il permesso manca. Il kernel garantisce invece che non l'abbia il programma del modello.
- Di un documento si legge solo l'inizio, 1400 byte, e solo se è testo semplice.
- La premessa riduce la probabilità che un modello segua ordini scritti in un documento, ma non la annulla. Oggi non ha conseguenze, perché una risposta è soltanto testo.
- Cancellare un file non garantisce che un esperto non ne ritrovi tracce sul disco: per questo servirà la cifratura.

## Verifica

Su Linux: letture senza permesso, permessi scaduti, orologio indietro, disco pieno, revoca durante una risposta, domande ricordate e cancellate, dati troppo lunghi, documenti nascosti, non testuali o con nomi simili.

In QEMU, scenario `intelligenza`: la stessa domanda senza permessi, con i documenti e la memoria permessi, e dopo la revoca. La pagina mostra ogni volta che cosa è stato letto, e il servizio conferma che il file delle domande non esiste più.
