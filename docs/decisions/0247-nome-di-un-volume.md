# 0247 — Nome di un volume nuovo

- **Stato:** Presa per delega, da rivedere con il responsabile del progetto
- **Data:** 28 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** decisione [0245](0245-finestra-per-dividere.md)

## Contesto

Un volume creato da NOVA OS non aveva un nome. Con due volumi della stessa dimensione sullo stesso disco non si capiva quale fosse quale, nemmeno su un altro sistema.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Quando | **Alla creazione** | Il volume è vuoto e nessuno lo sta usando: il nome si scrive insieme al resto |
| | Anche dopo | Serve un'operazione nuova su un volume che contiene dei file. Si può aggiungere |
| Disco preparato da RustyFiles | **Un campo nella domanda di conferma. Invio non conferma** | Il nome si scrive dove si decide, ma un disco si cancella solo con il suo pulsante |
| Obbligatorio | **No** | Chi ha un solo volume non ne ha bisogno |
| Lunghezza | **La stessa per ogni formato: 11 unità di UTF-16 e 16 byte di UTF-8** | exFAT ammette 11 unità, ext4 16 byte. Così il formato si può cambiare anche dopo aver scritto il nome |
| | Il massimo di ogni formato | Cambiando formato un nome già scritto smetterebbe di andare bene |
| Caratteri | **Lettere e cifre di ogni alfabeto, spazi e i segni `-` `_` `.` `'`** | Alcuni sistemi rifiutano gli altri segni, e un carattere invisibile può ingannare chi legge |

## Decisione

Il nome è `nova_volumes::Label`: un valore che esiste solo se rispetta le regole. Lo controllano il programma, il gestore dei dischi e il servizio che scrive il volume, ognuno per conto suo.

## Conseguenze

- In ext4 il nome sta solo nella descrizione principale, non nelle copie. Se si perde, si perde solo il nome.
- Un messaggio senza nome, come quelli di prima, resta valido.

## Verifica

- Su Linux: volumi exFAT ed ext4 con un nome, riletti dal codice di NOVA OS e controllati con `fsck.exfat` ed `e2fsck`. Nomi troppo lunghi o con altri segni rifiutati.
- Scenario `dischi-esterni` in QEMU: volumi creati con un nome, e nomi non validi rifiutati dal gestore.
- Scenario `rustyfiles` in QEMU: `anna` dà un nome a un disco mentre lo prepara.
- Scenario `rustydisks` in QEMU: `mario` scrive il nome di un volume, che poi compare in RustyDisks e in RustyFiles.
