# 0371 — Un motore per ogni sito

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** specifica, cap. 21.2; decisioni [0229](0229-servo-in-nova-os.md), [0236](0236-motore-di-nova-browser.md), [0238](0238-siti-veri.md), [0300](0300-schede-e-impostazioni-del-browser.md), [0309](0309-conservare-i-cookie.md) e [0370](0370-web-shield.md)

## Contesto

Il motore di NOVA Browser è un programma isolato: non ha rete, file né permessi. Era però uno solo per tutti i siti. Una pagina che, sfruttando un difetto di Servo, ne prendesse il controllo avrebbe trovato lì dentro le altre pagine aperte e i cookie di ogni sito. Servo da solo non sa ancora separare i siti in processi diversi in un sistema senza `fork`.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Che cos'è un sito | Il nome registrato: `posta.esempio.it` ed `esempio.it` sono lo stesso, `uno.github.io` e `due.github.io` no. L'elenco è la Public Suffix List, dentro alla libreria `psl` | È la regola degli altri browser: i server di uno stesso sito si parlano |
| Quando si cambia motore | Prima che parta la richiesta di una pagina intera di un altro sito: il motore la annuncia e attende. Il browser la apre nel motore di quel sito, oppure la lascia proseguire | Un motore non riceve mai la risposta di un sito non suo |
| Che cosa riceve un motore | Solo i cookie del suo sito | È ciò che un motore ingannato non deve trovare |
| Quanti motori | Uno per ogni GiB di memoria della sessione, da 1 a 5 | Ognuno occupa da 300 a 590 MiB e circa 40 thread |
| Motore di riserva | Uno sempre pronto per il prossimo sito. Finiti i posti, si chiude quello che nessuna scheda usa da più tempo | Avviarlo al momento costa circa 1,5 secondi, 25 in emulazione. In cambio, tornando a una pagina di molti siti fa la si ricarica |
| Thread e memoria del browser | Fino a 384 thread, come i grandi programmi per Linux ([decisione 0330](0330-programmi-con-molti-thread.md)), e 6 GiB. Prima 112 e 2,7 GiB | Con 112 il terzo motore non partiva. Sono limiti, non riserve |
| Memoria del computer quasi finita | Si chiudono i motori che nessuna scheda sta usando | Un sito lasciato si può ricaricare |
| Quando sono troppi | Si chiude quello usato da più tempo che nessuna scheda sta mostrando. Le sue pagine si ricaricano quando servono | La memoria è limitata |
| Indietro e avanti | Ogni scheda ricorda le pagine rimaste negli altri motori, e ci torna senza ricaricarle | È ciò che ci si aspetta |
| Moduli inviati a un altro sito, e finestre che parlano con la pagina che le ha aperte | Restano nel motore di partenza, che riceve i cookie di quel sito | I pagamenti e gli accessi con un altro servizio hanno bisogno di entrambe le pagine insieme |
| Se si può spegnere | Sì, nelle Impostazioni, alla voce «Un motore per ogni sito». Vale dall'apertura seguente | Se un sito non funziona, il rimedio deve essere vicino |

Un collegamento che cambia motore conta ancora come arrivo da un altro sito: i cookie `SameSite=Strict` non partono.

Poiché la richiesta attende il browser, Web Shield avvisa di un nome sospetto prima che quel sito riceva qualcosa, anche da un collegamento. Prima lo faceva solo per gli indirizzi scritti a mano.

## Alternative scartate

- **I processi separati di Servo:** usano `fork` e canali che NOVA OS non ha, e la separazione la deciderebbe il motore stesso, che è la parte di cui non ci si fida.
- **Un motore per ogni scheda:** più semplice, ma due schede dello stesso sito non si parlerebbero, e una scheda che passa da un sito all'altro li terrebbe insieme.
- **Un elenco scritto da noi dei nomi condivisi come `co.uk`:** sarebbe incompleto, e un errore unirebbe siti di proprietari diversi.

## Conseguenze

- **La separazione non è completa.** I riquadri (`iframe`) di altri siti restano nel motore della pagina che li contiene. Le immagini e i programmi di altri siti anche, come in ogni browser.
- Dopo un modulo inviato a un altro sito, il motore di partenza ha anche i cookie di quel sito, finché non si chiude.
- Con meno di 2 GiB per la sessione resta un motore solo, come prima.
- Il motore di un sito mai visitato va avviato: la prima pagina arriva più tardi.
- Un motore chiuso per fare posto perde ciò che le pagine non avevano salvato: testo scritto a metà, dati della sessione, suoni in sottofondo.
- Quando una scheda torna a un sito già visitato riprende la sua pagina di prima, perché il sito conserva lì i dati della sessione, per esempio di un accesso. «Indietro» percorre quindi prima le pagine di quel sito, poi quelle viste nel frattempo.
- Passando da un motore all'altro il sito nuovo non sa da quale pagina si arriva (`Referer`).
- `psl` contiene l'elenco di una certa data: i nomi condivisi più recenti si riconoscono solo aggiornandola.

## Verifica

Con motori simulati: passaggio, ritorno, cookie per sito, scelta di quale chiudere, moduli, finestre aperte da una pagina, scelta spenta. Su Linux con motori veri, `examples/siti.rs`: tornando indietro il sito non riceve altre richieste, e i motori non superano il massimo. In QEMU, scenario `browser-siti`: due siti in due motori, e il ritorno al primo.
