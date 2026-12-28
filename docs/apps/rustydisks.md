# RustyDisks

Controlla e ripara i dischi esterni in formato ext4. Le scelte e i motivi sono nella [decisione 0211](../decisions/0211-rustydisks.md); il lavoro sul disco lo fa un [servizio separato](../storage/riparazione-dischi.md). Il nome è provvisorio.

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
| **Lascia il disco** | Finisce, e il disco si può usare o togliere |

**Nulla si elimina senza una conferma.** Per ogni parte «Non eliminare» è già scelto, e un comando per eliminarle tutte non c'è. Se i file non sono ancora stati copiati altrove, RustyDisks propone prima di farlo.

Ogni eliminazione è annotata in un rapporto nei Documenti, `Riparazione 1.txt` e seguenti, prima e dopo averla eseguita.

## Permessi

- Vede i nomi e le dimensioni dei dischi esterni, non i loro file.
- Non può leggere né scrivere un disco, né i documenti: chiede al servizio, che lavora solo sul disco scelto.
- La aprono soltanto l'utente e RustyFiles.
- Durante il lavoro nessun'altra applicazione può usare quel disco. Se qualcuno lo sta già usando, RustyDisks chiede di chiudere quel programma.

## Prove

- **Su Linux:** la finestra con mouse e tastiera e un servizio simulato: conferme ripetute, disco cambiato dopo l'anteprima, copia incompleta, interruzioni, servizio che si ferma, testo al 200% nella finestra più piccola.
- **Su Linux, con la scrivania e il servizio veri:** lo stesso percorso della prova in QEMU, su copie degli stessi dischi.
- **In QEMU, scenario `rustydisks`:** `mario` parte da RustyFiles, copia i file nei Documenti, conferma una perdita su tre e lascia il disco. `anna`, con testo grande, sola tastiera e lettore dello schermo, conferma le altre due e corregge. Dopo lo spegnimento `nova-dev` controlla il disco con `e2fsck`, confronta i file rimasti e quelli copiati con gli originali, e controlla che gli altri due dischi non siano cambiati.

## Limiti attuali

- Solo dischi esterni con volumi ext4: gli altri compaiono, ma non si possono scegliere.
- Una copia interrotta ricomincia da capo.
- La durata su dischi grandi non è stata misurata.
- Provato soltanto con dischi simulati in QEMU, mai con un disco fisico.
