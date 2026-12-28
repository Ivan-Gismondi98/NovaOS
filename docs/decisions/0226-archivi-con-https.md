# 0226 — Archivi con connessioni cifrate

- **Stato:** Presa durante la delega della notte del 27 dicembre, da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** decisioni [0064](0064-archivi-di-pacchetti.md), [0127](0127-connessioni-cifrate.md) e [0225](0225-rustystore.md)

## Contesto

Gli archivi si scaricavano solo con `http`. La firma impedisce di cambiarli, ma chi osserva la rete vedeva quali applicazioni si installano. Quando la 0064 è stata scritta, NOVA OS non aveva ancora TLS.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Come si chiede | Un indirizzo che comincia con `https` | È ciò che tutti conoscono, e l'indirizzo lo scrive l'utente |
| `http` | Resta | I dati sono comunque firmati, e chi pubblica per sé può non avere un certificato |
| Chi garantisce per il server | Le autorità riconosciute da Mozilla, come per ogni programma che usa `nova-tls` | Un certificato non valido interrompe la connessione, senza eccezioni |
| La firma dell'archivio | Si controlla sempre, anche con `https` | Il certificato dice quale server risponde, non chi ha preparato le applicazioni |
| Passaggio da `https` a `http` | Mai, nemmeno se il server lo chiede | I rinvii ad altri indirizzi continuano a non essere seguiti |

Vale anche per la ricerca delle nuove versioni del sistema, che usa lo stesso programma. Nessuna libreria esterna nuova.

## Alternative

- **Solo `https`.** Escluderebbe gli archivi personali senza rendere più sicuro ciò che si installa.
- **Provare `https` e ripiegare su `http`.** Chi controlla la rete potrebbe provocare il ripiego senza che si veda.

## Verifica

Su Linux: uno scaricamento cifrato riuscito, sette certificati rifiutati, una risposta alterata, e ogni forma di indirizzo. In QEMU, scenario `rustystore`: un server con un certificato di un'autorità sconosciuta viene rifiutato. Una connessione cifrata riuscita dentro NOVA OS è provata dallo scenario `permessi`, con un'autorità di prova.
