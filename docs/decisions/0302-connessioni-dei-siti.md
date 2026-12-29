# 0302 — Più connessioni per i siti, richieste ripetute e fogli di stile annunciati

- **Stato:** Approvata per delega; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha chiesto il 29 dicembre 2026 di correggere le pagine che si vedono male
- **Riferimenti:** specifica, cap. 22; decisioni [0073](0073-rete-dei-programmi-linux.md), [0238](0238-siti-veri.md) e [0301](0301-resa-dei-siti.md)

## Contesto

Con siti veri, alcune pagine arrivavano senza immagini o senza programmi. ANSA perdeva la foto principale, il Corriere quindici programmi, anche se i server rispondevano. Le cause erano tre. Altri siti, come hex.pm, restavano senza stile.

- Con HTTP/2 un server invita a passare a un'altra connessione dopo un certo numero di richieste. Il browser credeva che la vecchia bastasse ancora: faceva attendere la nuova dieci secondi e poi la rifiutava.
- Una richiesta arrivata mentre il server chiudeva andava persa. Gli altri browser la ripetono, Servo no.
- Il browser teneva al massimo otto connessioni, il limite del servizio di rete. Una pagina di notizie si collega a trenta server. E il quinto nome cercato insieme agli altri veniva rifiutato.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Connessione chiesta quando ce n'è già una HTTP/2 | Si apre, se il motore l'ha chiesta dopo che l'altra era pronta | Se avesse potuto usare l'altra non l'avrebbe chiesta |
| Richiesta rimasta senza risposta | Si ripete fino a due volte, solo se legge (`GET` o `HEAD`) e non ha un contenuto | Ripetere un acquisto lo farebbe due volte |
| Pagina fermata dall'utente | Il browser lo dice al motore, che non ripete nulla | «Interrompi» deve interrompere |
| Connessioni e porte UDP | 32 per programma e 48 in tutto, erano 8 e 16 | Un programma può attenderne al massimo 64 insieme; il servizio ne regge 48 senza superare gli oggetti concessi dal kernel |
| Nomi cercati insieme | 8 per programma e 16 in tutto, erano 4 e 8. Oltre, il browser attende | Un nome in più non deve diventare un sito irraggiungibile |
| Fogli di stile annunciati con `nonce` | Una modifica di due righe a `servo-script`, applicata a una copia mentre si prepara il motore | Allentare il controllo toglierebbe una difesa del sito; una copia intera nel repository pesa 14 MB |

## Conseguenze

- Il servizio di rete può usare fino a 14 MiB, erano 12.
- Un programma da solo non può occupare tutte le connessioni: ne restano 16 per gli altri. Due insieme sì.
- Il motore e il browser devono essere della stessa versione, come già oggi: viaggiano nello stesso pacchetto.

## Alternative

- **Leggere nel browser i messaggi HTTP/2**, per sapere quando un server saluta. Il browser cifra e trasporta: leggere anche il contenuto aggiungerebbe codice esposto ai siti, fuori dal motore isolato.
- **Nessun limite per programma.** Un programma difettoso toglierebbe la rete a tutti.
