# RustyVault

Conserva le password in un archivio cifrato sul computer. Le scelte e i motivi sono nella [decisione 0230](../decisions/0230-rustyvault.md). Il nome è provvisorio.

> **Versione di prova.** La cifratura usa librerie note, ma nessun esperto ne ha ancora controllato l'uso. Non affidarle l'unica copia di una password importante.

![RustyVault in NOVA OS: le password conservate, e una voce con la password copiata](../design/prototipo/nova-os-rustyvault.jpg)

*Schermate reali in QEMU, affiancate, con password inventate.*

## Uso

1. Scegli una **password principale** di almeno 12 caratteri, diversa da quella con cui accedi.
2. Scrivi su carta la **chiave di recupero**: si vede una volta sola, e apre l'archivio se dimentichi la password.
3. Con **Nuova** aggiungi una voce. **Creane una sicura** propone una password casuale di 20 caratteri.
4. In una voce puoi copiare o mostrare la password. Quella copiata sparisce dagli appunti dopo un minuto.

Le [copie di sicurezza](../storage/copie-di-sicurezza.md) automatiche comprendono l'archivio. Quando ripristini una copia intera lo trovi accanto ai documenti, in `Password dalla copia.vault`.

Dopo cinque minuti senza utilizzo l'archivio si chiude: ciò che non hai salvato si perde. RustyVault segnala le password brevi, comuni, prevedibili o usate più volte, ma decidi tu.

**Salva una copia** scrive l'archivio cifrato dove vuoi, per esempio su un disco esterno. Su un altro computer la riprendi con **Ho già una copia**, e la password principale che avevi quando l'hai salvata. Una copia non sostituisce mai un archivio che funziona, soltanto uno alterato.

**Cambia la password principale** chiede quella attuale e dà anche una nuova chiave di recupero. Le copie vecchie del file si aprono ancora con le chiavi vecchie.

## Usare una password in NOVA Browser

Nella voce scrivi il sito, per esempio `esempio.it`. In quella pagina premi la chiave accanto all'indirizzo: si apre una finestra di sistema, che chiede la password principale e mostra solo le voci di quel sito. Scegline una, clicca un campo della pagina e poi **Metti il nome** o **Metti la password**. Il browser non legge l'archivio, riceve solo la voce scelta e la dimentica dopo un minuto o quando la pagina passa a un altro sito. Un indirizzo che somiglia non basta: se la voce non compare, controlla dove ti trovi. Scelte e limiti: [decisione 0359](../decisions/0359-password-di-rustyvault-nel-browser.md).

## Che cosa può fare il programma

Riceve soltanto la finestra e la propria cartella, diversa per ogni utente. Per salvare o riprendere una copia si apre la [finestra di sistema](../decisions/0206-salvare-dove-vuole-l-utente.md): RustyVault vede solo il file scelto. Non ha la rete, non vede i documenti e non chiede permessi. Un amministratore può eliminare il file, ma non leggerlo.

## Archivio

`applications/nova-password-archive` scrive un solo file, `password.vault`:

| Parte | Contenuto | Chi la legge |
|---|---|---|
| Inizio | Versione, numero casuale dell'archivio, costo di Argon2id e sale | Tutti |
| Due chiavi | La chiave del contenuto, cifrata con la password principale e con la chiave di recupero | Chi ha una delle due |
| Contenuto | Le voci, con zeri fino a un multiplo di 4 KiB | Chi ha la chiave del contenuto |

Ogni parte cifrata con XChaCha20-Poly1305 è legata all'archivio e al proprio uso: una modifica o uno scambio si riconoscono. Si scrive prima un file nuovo, poi prende il posto del precedente: un'interruzione non lo rovina.

## Prove

- **Su Linux, archivio:** le due chiavi, ogni byte modificato, file incompleto, parti di due archivi mescolate, chiavi vecchie rifiutate dopo il cambio, numeri casuali assenti, limiti, confronto con l'implementazione di riferimento di Argon2.
- **Su Linux, finestra:** con la tastiera, un disco finto e la cifratura vera. Creazione, ricerca, copia, modifica, eliminazione, disco pieno, blocco dopo cinque minuti, recupero, file alterato o illeggibile, copia salvata e ripresa, testo al 200% nella finestra più piccola.
- **In QEMU, scenario `rustyvault`:** `mario` crea l'archivio, conserva una password, la incolla in un campo, salva una copia tra i documenti, chiude, sbaglia la password e riapre. `anna` trova il proprio archivio ancora da creare. Ogni punto dello schermo si confronta con l'immagine attesa, tranne la chiave di recupero. Poi Linux apre il file con la password principale e controlla che nulla sia in chiaro.
- **In QEMU, scenario `rustyvault-copia`:** `mario` non ha un archivio, e tra i documenti trova due copie fatte altrove, una con un byte cambiato. Con **Ho già una copia** rinuncia, poi sceglie quella alterata, che viene rifiutata, e quella buona: con una password sbagliata non succede nulla, con quella giusta ritrova la voce. Chiude RustyVault, lo riapre e l'archivio c'è ancora. Alla fine Linux controlla che sia identico alla copia scelta, e che le copie non siano cambiate.

## Limiti attuali

- Una copia si riprende in QEMU dai documenti. Da un disco esterno e su un computer vero non è ancora provato.
- Non si importano le password di altri programmi. NOVA Browser le usa, ma non propone di conservarne una nuova.
- Una nota ha una sola riga.
- L'archivio non si chiude quando si blocca lo schermo, ma solo dopo cinque minuti.
- Per aprirlo servono 64 MiB di memoria liberi.
- Il blocco e la sparizione dagli appunti sono provati con un orologio finto, non aspettando davvero.
