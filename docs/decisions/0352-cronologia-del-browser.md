# 0352 — Cronologia di NOVA Browser

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** specifica, cap. 22.1 e 22.4; decisioni [0303](0303-preferiti.md) e [0309](0309-conservare-i-cookie.md)

## Contesto

Le pagine visitate si dimenticavano con la finestra: per ritrovarne una bisognava averla tra i preferiti. La specifica prevede una cronologia locale di 30 giorni, che si elimina per periodo o per sito.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove | Un file cifrato nella cartella del browser, con la stessa chiave dei cookie | Dice molto di una persona. Senza la password dell'utente non si legge |
| Quanto dura | 30 giorni, al massimo 10.000 visite e 2 MiB | È il valore della specifica. Oltre i limiti si perdono le più vecchie |
| Che cosa si conserva | Ora, indirizzo e titolo. Una visita al giorno per indirizzo, l'ultima | L'elenco resta leggibile |
| Che cosa si toglie | Nome utente, password, codici di tracciamento e parametri noti come segreti | Servono al sito in quel momento, non a ritrovare la pagina |
| Che cosa non entra | Pagine del browser, pagine non arrivate | Non sono visite |
| Come si elimina | Una visita, un sito, un periodo o tutto. Vale subito anche sul disco | È la richiesta della specifica |
| All'inizio | Accesa, con un interruttore nella stessa pagina. Spegnerla elimina ciò che c'era | È il comportamento atteso da un browser, e la scelta sta accanto al suo effetto |
| Dove si apre | Ctrl+H, o «Cronologia» nella pagina iniziale | Ctrl+H è la scorciatoia degli altri browser |

Se i segreti dell'utente non sono aperti la cronologia resta in memoria, come i cookie. Le pagine non la vedono: il motore riceve solo l'indirizzo da aprire.

## Alternative scartate

- **Un file leggibile**, come per i preferiti: quelli li sceglie l'utente, le visite si registrano da sole.
- **Suggerire le pagine mentre si scrive l'indirizzo**: mostra le visite a chi guarda lo schermo. Si può aggiungere con una scelta a parte.

## Conseguenze

- Una [copia di sicurezza](../storage/copie-di-sicurezza.md) può contenere una cronologia eliminata in seguito, sempre cifrata, finché la copia non scade.
- Le visite più vecchie di 30 giorni si eliminano quando il browser si apre: se non si apre più, il file resta, cifrato.
- La scrittura attende tre secondi per non ripeterla a ogni pagina: un'interruzione improvvisa può perdere le ultime visite.
- Un codice segreto con un nome sconosciuto, o dentro al percorso dell'indirizzo, si conserva.
- Manca una finestra che non ricordi nulla.
- La grandezza del file dice all'incirca quante pagine contiene.

## Verifica

Su Linux: visite, ricerca, eliminazione, limiti, file alterato, scelta spenta. In QEMU, scenario `browser-cronologia`: le pagine si ritrovano dopo la chiusura, si cercano e si eliminano, un altro utente non le vede, e nel file non si legge alcun indirizzo.
