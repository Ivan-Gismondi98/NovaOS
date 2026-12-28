# 0237 — Finestra di NOVA Browser

- **Stato:** Approvata; i dettagli sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor ha approvato il piano della seconda tappa, con le scelte consigliate, il 28 dicembre 2026
- **Riferimenti:** specifica, cap. 22; decisioni [0229](0229-servo-in-nova-os.md) e [0236](0236-motore-di-nova-browser.md)

## Contesto

Il motore della [decisione 0236](0236-motore-di-nova-browser.md) funzionava solo dentro una prova. Serve una finestra che lo usi senza fidarsi di ciò che mostra, su computer che possono non avere abbastanza memoria.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Pacchetto | Uno solo, `nova-browser`, con finestra e motore | Le due parti cambiano insieme, e si installa una cosa sola |
| Chi può avviare un motore | Solo un'applicazione con `motore = sì` nel manifesto, e solo quello del proprio pacchetto. RustyStore e le Impostazioni lo mostrano | Le altre applicazioni non vedono il programma che lo esegue |
| Permessi del browser | Nessuno, nemmeno la rete | In questa tappa non gli servono: ciò che non ha non può perderlo |
| Siti veri | Tappa 3, con certificati e cookie. Un indirizzo vero mostra un avviso | Prima si prova la finestra con pagine che non cambiano |
| Testo che non è un indirizzo | Un avviso, senza cercarlo | Nulla di ciò che si scrive esce dal computer. Il motore di ricerca si sceglie nella tappa 3 |
| Memoria | Il browser si apre solo se la sessione ha 700 MiB liberi, altrimenti spiega perché | Senza, il motore si interromperebbe a metà pagina |
| Finestre | Una, con un motore | Le schede sono la tappa 4 |
| Thread | Fino a 112 per il browser, di cui 96 per il motore, e 192 per la sessione, che prima ne aveva 128. Il totale del sistema resta 256 | Con 128 non restava posto per le altre applicazioni |
| Pagina nella finestra | Un componente `Page` di `nova-ui`: riceve l'immagine e restituisce puntatore, dita e tasti | La pagina non può disegnare sopra la barra dell'indirizzo |
| Menu, avvisi e domande della pagina | Li disegna il browser sotto la barra, con l'indirizzo di chi li chiede | Una pagina non può farli passare per messaggi del sistema |
| Appunti | La pagina riceve testo solo quando l'utente incolla, e lo consegna solo quando l'utente copia | Non può leggerli da sola |
| Motore perso | Una pagina con «Riapri», che ne avvia un altro | La finestra e le altre applicazioni restano |
| Pagina che non arriva | Dopo 60 secondi il motore si considera bloccato | Le pagine sono nel pacchetto. Con i siti veri il limite va rivisto |
| Cronologia | Solo in memoria, finché la finestra è aperta | Preferiti e cronologia sono la tappa 5 |

## Dettagli da conoscere

- Servo può annunciare il titolo di una pagina prima del suo indirizzo, e non ripete un titolo uguale al precedente. Il motore lo rimanda quindi dopo ogni indirizzo.
- La scrivania sceglie l'icona di NOVA Browser dall'identificativo del pacchetto. Quando le applicazioni potranno avere icone proprie, questa eccezione va tolta.

## Alternative

- **Due pacchetti, finestra e motore.** L'aggiornamento della sola finestra sarebbe di pochi MiB, ma servirebbero dipendenze tra pacchetti, che NOVA OS non ha.
- **Un permesso da chiedere all'utente per il motore.** Una domanda a cui non saprebbe rispondere: il motore è più limitato di un'applicazione qualsiasi.
- **Più thread in tutto il sistema.** Il kernel li esamina tutti a ogni scelta: si decide nella tappa 4.
