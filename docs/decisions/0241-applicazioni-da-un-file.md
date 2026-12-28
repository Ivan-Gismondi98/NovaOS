# 0241 — Applicazioni installate, aggiornate e rimosse dalle Impostazioni

- **Stato:** Scelte prese durante la delega della notte del 27 dicembre, da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** decisioni [0060](0060-formato-dei-pacchetti.md), [0061](0061-installazione-dei-pacchetti.md), [0205](0205-finestra-per-scegliere-un-file.md) e [0218](0218-pagina-aggiornamenti.md), che completa

## Contesto

Il servizio dei pacchetti installa, aggiorna e rimuove applicazioni firmate. L'utente non aveva però un programma con cui chiederlo.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove | Pagina «Applicazioni e permessi» delle Impostazioni | L'elenco delle applicazioni è già lì, e nessun altro programma riceve un canale verso il servizio |
| Da dove arriva | Un file `.nova` scelto nella finestra di sistema, anche da una chiavetta | Il server di RustyStore non è ancora deciso, e le Impostazioni non vedono i documenti |
| Chi | Un amministratore, che riscrive la password | Vale per tutti gli utenti del computer |
| Che cosa si legge prima | Nome, versione, quale sostituisce, editore dichiarato, firma, grandezza e permessi, con quelli nuovi in evidenza | L'utente decide sapendo che cosa cambia |
| Che cosa garantisce la firma | Lo dice una frase: nessuno ha alterato il file dopo l'autore, non che ci si possa fidare di lui | Un segno di spunta farebbe pensare a un controllo che NOVA OS non fa |
| Firma mostrata | Le prime 16 cifre della chiave pubblica | Bastano a confrontarla con quella dell'autore |
| Che cosa si controlla | Firma e versione prima della password. Il servizio ripete tutto e controlla ogni file | Le Impostazioni non hanno alcun potere sulle applicazioni |
| Rimozione | Dopo una conferma. Documenti e dati dell'applicazione restano | Eliminarli è un'altra decisione, che spetta a ciascun utente |
| Permessi | Installare non ne concede | Li sceglie chi usa l'applicazione, come prima |

L'intestazione accettata dall'utente è quella che le Impostazioni consegnano al servizio: se il file cambia dopo la lettura, il contenuto non corrisponde più e l'installazione si annulla.

## Alternative

- **Un programma separato, RustyStore.** Servirà per cercare applicazioni in un archivio. Per un solo file aggiungerebbe un secondo programma con gli stessi diritti.
- **Aprire il file con un doppio clic da RustyFiles.** Comodo, ma un clic su un file ricevuto da altri porterebbe già alla richiesta della password. Si può aggiungere in seguito.
- **Eliminare i dati insieme all'applicazione.** Riguarderebbe anche gli altri utenti.

## Conseguenze

- Il servizio dei pacchetti offre alla sessione altri canali con gli stessi diritti (`Share`): il gestore delle applicazioni ne dà uno alle Impostazioni.
- La scrivania rilegge le applicazioni all'apertura di ogni menu, e non più soltanto ogni minuto.
- Manca un modo per eliminare i dati di un'applicazione rimossa.

## Verifica

Su Linux, prove di `rusty-settings`. In QEMU lo scenario `impostazioni-applicazioni`: due file alterati rifiutati, un'applicazione installata, aperta e aggiornata mentre è in uso, un'altra rimossa, e un utente standard che non può farlo. Alla fine Linux controlla disco e registro.
