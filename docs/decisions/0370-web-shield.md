# 0370 — Web Shield

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** specifica, cap. 21.2 e 21.3; decisioni [0238](0238-siti-veri.md), [0304](0304-scaricare-i-file.md) e [0352](0352-cronologia-del-browser.md)

## Contesto

La specifica chiede che il browser protegga da chi segue l'utente tra un sito e l'altro, da chi finge di essere un altro e dai file ingannevoli, con tre modalità, senza troppi falsi allarmi e senza promettere di riconoscere ogni truffa. I cookie valevano già solo per il sito mostrato, ma le richieste ai tracciatori partivano: bastano queste a dire chi guarda quale pagina.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Elenco dei tracciatori | Scritto per NOVA OS: circa cento servizi, divisi in pubblicità, statistiche, social network e servizi che caricano programmi di altri | EasyList, Disconnect e gli elenchi simili hanno licenze che ne limitano l'uso, e quella di NOVA OS non è ancora scelta |
| Chi ferma le richieste | Il motore, prima che la connessione esista | Solo lui sa da quale scheda e da quale pagina parte una richiesta |
| Che cosa non si ferma mai | Le pagine intere, e i servizi dentro ai siti della stessa azienda | Un clic resta un clic, e il sito di chi offre un servizio deve funzionare |
| Modalità Equilibrata, quella iniziale | Pubblicità e statistiche | Toglierle non rompe quasi mai una pagina |
| Modalità Severa | Anche social network e servizi che caricano programmi | Alcuni siti li usano per funzionare |
| Modalità Personalizzata | Ogni genere ha il suo interruttore | È la richiesta della specifica |
| Eccezioni | Per sito, dallo scudo accanto all'indirizzo. La pagina si ricarica | Se una pagina si rompe il rimedio deve essere vicino |
| Nomi che ingannano | Avviso, con «Apri comunque», se un nome somiglia a quello di un sito visitato, tra i preferiti o di trenta aziende molto imitate; se mescola alfabeti; se contiene il nome di un'azienda con parole come «accesso»; se è solo un numero | Un nome onesto può somigliare a un altro: decide l'utente, e la scelta resta |
| Password in chiaro | Un avviso per pagina, quando si entra in un campo password di una pagina non cifrata | Chi sta lungo la strada la può leggere |
| File | Avviso se il nome è di un programma, più forte se finge di essere un documento (`fattura.pdf.exe`) | Il nome si può leggere prima di scaricare |
| Dove si decide | Sul computer. Nessun indirizzo si invia, nemmeno abbreviato | Specifica, cap. 21.3 |

Le regole sono in `browser/nova-web-shield`, che non usa rete né file. Il motore non è affidabile: se una pagina lo controllasse potrebbe non fermare nulla, come se lo scudo fosse spento, ma non potrebbe togliere gli avvisi sui nomi, che sono del browser.

## Alternative scartate

- **Un servizio che riceve gli indirizzi e risponde se sono pericolosi:** riconosce molte più truffe, ma dice a qualcuno dove si naviga.
- **Fermare le connessioni nel browser**, come quelle verso la rete di casa: un motore ingannato non lo potrebbe evitare, ma il browser non sa per quale pagina è una connessione, e l'eccezione per un sito varrebbe per tutte le schede.
- **Impedire del tutto di aprire un nome sospetto:** gli indizi sbagliano.

## Conseguenze

- L'elenco non è completo e invecchia: si aggiorna solo con il browser.
- Non si riconosce un tracciatore nascosto dietro un nome del sito stesso, né uno che risponde da un indirizzo utile ad altro.
- Non passano dal controllo i canali sempre aperti (WebSocket) e le richieste dei programmi in secondo piano che valgono per più pagine.
- La pubblicità scelta dal sito e servita da lui resta, compresa quella dentro ai video.
- Un sito può accorgersi che le richieste non partono, e chiedere di spegnere lo scudo.
- Un sito che inganna con un nome qualsiasi non si riconosce. Il controllo avviene prima che la richiesta parta; con un solo motore, un collegamento può invece averla già mandata: vedere la [decisione 0371](0371-un-motore-per-ogni-sito.md).
- Il controllo dei nomi usa la cronologia: senza, restano i preferiti e le aziende dell'elenco.
- Il contenuto dei file non si esamina.
- I siti con protezione spenta e i nomi accettati si scrivono in chiaro nella cartella del browser, come i preferiti.

## Verifica

Su Linux: regole, nomi onesti e ingannevoli, nomi alterati a caso; finestra con un motore simulato; motore vero con siti simulati, in cui il tracciatore non riceve nulla finché l'utente non spegne lo scudo. In QEMU, scenario `browser-siti`: le stesse richieste arrivate ai siti su Linux, e le stesse immagini.
