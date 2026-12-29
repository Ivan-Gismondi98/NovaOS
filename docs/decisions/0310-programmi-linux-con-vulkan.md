# 0310 — Programmi per Linux che disegnano con Vulkan

- **Stato:** Piano approvato, dettagli da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** il piano, dal responsabile del progetto il 29 dicembre 2026
- **Riferimenti:** roadmap, Fase 14B; decisioni [0074](0074-applicazioni-linux.md) e [0231](0231-finestre-dei-programmi-linux.md)

## Contesto

Le applicazioni di ArtCraft, richieste per RustyStore, sono programmi in Rust per Linux che disegnano solo con una scheda grafica, attraverso Vulkan. NOVA OS non offre Vulkan ai programmi, e il limite di 128 MiB per i programmi Linux non basta: all'apertura ne usano da 145 a 566.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Disegno | Il pacchetto contiene Mesa `lavapipe`, che esegue Vulkan con il processore e consegna le immagini in memoria condivisa | Il sistema non cambia e il programma non riceve alcun accesso alla scheda grafica |
| Programma | L'archivio ufficiale, con versione e impronta fissate nel codice, senza modifiche | Nome e marchio sono dei loro autori, e le copie non ufficiali in circolazione sono molte |
| Memoria | Nuova chiave del manifesto `memoria`, da 128 a 2048 MiB, solo per i programmi con `finestre = sì`. Dal 29 dicembre 2026 anche con `terminale = sì`, per la seconda tappa del piano approvato per il terminale | Il limite resta basso per gli altri. RustyStore e le Impostazioni mostrano la quantità prima di installare |
| Avvio | L'applicazione non si apre se non è libera almeno la memoria dichiarata | Finita la memoria il programma si chiude senza poter salvare |
| Documenti | Se può modificarli, un programma con finestre ha `/documenti` come cartella iniziale. Preferenze e copie temporanee restano in `/dati`, con le variabili `XDG_…_HOME` | WordCraft propone di salvare nella cartella iniziale: in `/dati` l'utente non ritroverebbe il file. Un programma che ignora quelle variabili può lasciare file nascosti tra i documenti |
| Pubblicazione | Nessuna: il pacchetto si prepara in locale | Richiede la chiave definitiva, il controllo delle licenze e un'autorizzazione separata |

## Alternative

- **Un driver Vulkan per la scheda grafica vera.** Darebbe la velocità di Linux, ma è un lavoro della fase sull'accelerazione grafica.
- **Un limite più alto per tutti i programmi Linux.** Un programma qualsiasi potrebbe occupare gran parte della memoria senza che l'utente lo sappia.
- **Compilare le applicazioni per NOVA OS.** Richiederebbe di modificarle e di seguirne ogni versione, e il risultato non potrebbe usare il loro nome.
- **Mesa in comune tra le applicazioni.** Farebbe risparmiare circa 200 MB per ognuna. Conviene quando saranno più di una.

## Conseguenze

- Ogni pacchetto occupa da solo quasi mezzo gigabyte, e Mesa e LLVM vanno aggiornati con lui.
- Mesa prepara codice durante l'esecuzione. Funziona senza memoria scrivibile ed eseguibile insieme, che NOVA OS continua a vietare.
- Il disegno impegna il processore: su un computer lento un'applicazione può rispondere in ritardo.

## Verifica

Scenario `wordcraft` in QEMU: il programma ufficiale si apre, riceve del testo, salva nei Documenti e si chiude. Il file si rilegge poi su Linux con il programma da riga di comando della stessa versione.
