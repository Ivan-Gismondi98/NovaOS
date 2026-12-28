# RustyDisks

Controlla e ripara i dischi esterni in formato ext4, ne allunga i volumi e divide i dischi in più volumi. Le scelte e i motivi sono nelle decisioni [0211](../decisions/0211-rustydisks.md), [0244](../decisions/0244-finestra-per-allungare.md), [0245](../decisions/0245-finestra-per-dividere.md) e [0247](../decisions/0247-nome-di-un-volume.md); la riparazione la fa un [servizio separato](../storage/riparazione-dischi.md). Il nome è provvisorio.

![RustyDisks in NOVA OS: la domanda su una parte irrecuperabile di un file in NOVA Pure, con «Non eliminare» già scelto, e l'esito della riparazione con testo grande in NOVA Deep Blue](../design/prototipo/nova-os-dischi.jpg)

*Schermate reali in QEMU, affiancate, con un disco danneggiato apposta.*

## Uso

1. Apri RustyDisks, oppure scegli **Controlla un disco…** in [RustyFiles](rustyfiles.md).
2. Scegli il disco e premi **Controlla**. Il controllo legge soltanto.
3. L'esito distingue ciò che si corregge senza perdere nulla da ciò che non si può recuperare.

| Comando | Effetto |
|---|---|
| **Copia i file…** | Copia tutto ciò che si legge nei Documenti o su un altro disco, in una cartella nuova. Un rapporto elenca i file non uguali agli originali |
| **Correggi** | Corregge senza eliminare nulla |
| **Rivedi le parti…** | Mostra le parti irrecuperabili una alla volta: dove si trovano, quanto si legge ancora e che cosa resterebbe |
| **Allunga…** | [Allunga il volume](#allungare-un-volume). Compare se è integro e ha spazio libero dopo di sé |
| **Completa…** | Finisce un allungamento interrotto |
| **Lascia il disco** | Finisce, e il disco si può usare o togliere |

**Nulla si elimina senza una conferma.** Per ogni parte «Non eliminare» è già scelto, e un comando per eliminarle tutte non c'è. Se i file non sono ancora stati copiati altrove, RustyDisks propone prima di farlo.

Ogni eliminazione è annotata in un rapporto nei Documenti, `Riparazione 1.txt` e seguenti, prima e dopo averla eseguita.

## Allungare un volume

1. Controlla il volume. Se ha problemi, prima si correggono.
2. Premi **Allunga…** e scegli la lunghezza nuova con il cursore. All'inizio comprende tutto lo spazio libero che segue il volume.
3. Chiudi gli altri volumi dello stesso disco e premi **Allunga**.

I file restano dove sono. Un volume allungato non si può più accorciare. Se il disco viene tolto a metà, controllalo di nuovo: RustyDisks propone di correggerlo, se serve, e poi di completare.

Non si propone per i dischi senza una tabella GPT e per meno di 8 MiB liberi.

## Dividere un disco

Scegli **Dividi in volumi** in alto. Ogni disco esterno compare con i suoi volumi e il suo spazio libero.

- **Crea un volume…** usa lo spazio libero scelto. Il formato è exFAT, per i file da leggere anche con altri sistemi, oppure ext4, per le copie di sicurezza di NOVA OS. La dimensione si sceglie con il cursore: all'inizio comprende tutto lo spazio. Il nome è facoltativo: fino a 11 lettere, cifre, spazi, punti, apostrofi o trattini, 8 in greco e cirillico. Senza un nome, il volume compare con la sua dimensione.
- **Elimina…** mostra prima che cosa contiene il volume: i primi cinque nomi, quanti sono in tutto e se ci sono copie di sicurezza. «Non eliminare» è già scelto.

Gli altri volumi non cambiano. Un volume in uso non si elimina: prima si chiude il programma che lo sta usando.

![Un disco diviso in volumi con RustyDisks in NOVA OS: la scelta di formato, dimensione e nome, e il volume «viaggi 26» subito presente anche in RustyFiles](../design/prototipo/nova-os-volumi.jpg)

*Schermate reali in QEMU, affiancate, con dischi virtuali.*

Non si può dividere un disco senza una tabella GPT: la finestra lo dice. Per prepararlo da capo, perdendo ciò che contiene, c'è [RustyFiles](rustyfiles.md).

## Permessi

- Vede i nomi e le dimensioni dei dischi esterni. Il suo permesso comprende anche i file, ma ne legge solo i nomi nella cartella principale, e solo quando chiedi di eliminare un volume.
- Per la riparazione non scrive sul disco né nei documenti: chiede al servizio, che lavora solo sul disco scelto.
- La aprono soltanto l'utente e RustyFiles.
- Durante il lavoro nessun'altra applicazione può usare quel disco. Se qualcuno lo sta già usando, RustyDisks chiede di chiudere quel programma.

## Prove

- **Su Linux:** la finestra con mouse e tastiera e un servizio simulato: conferme ripetute, disco cambiato dopo l'anteprima, copia incompleta, interruzioni, servizio che si ferma, volumi allungati, completati o rifiutati, volumi creati ed eliminati, testo al 200% nella finestra più piccola.
- **Su Linux, con la scrivania e il servizio veri:** lo stesso percorso della prova in QEMU, su copie degli stessi dischi.
- **In QEMU, scenario `rustydisks`:** `mario` parte da RustyFiles, copia i file nei Documenti, conferma una perdita su tre e lascia il disco. Poi allunga il volume di un altro disco, e nello spazio che resta ne crea uno senza nome, lo elimina e lo crea di nuovo con un nome. `anna`, con testo grande, sola tastiera e lettore dello schermo, conferma le altre due e corregge. Dopo lo spegnimento `nova-dev` controlla il disco con `e2fsck`, confronta i file rimasti e quelli copiati con gli originali, e controlla che il volume allungato occupi tutta la sua partizione e conservi il suo file, e verifica il volume nuovo con `fsck.exfat`, se è installato.

## Limiti attuali

- Si controllano e si riparano solo i volumi ext4 dei dischi esterni: gli altri compaiono, ma non si possono scegliere.
- Il nome si sceglie solo quando si crea un volume, non dopo.
- Un volume eliminato non si recupera.
- Una copia interrotta ricomincia da capo.
- La durata su dischi grandi non è stata misurata.
- Provato soltanto con dischi simulati in QEMU, mai con un disco fisico.
