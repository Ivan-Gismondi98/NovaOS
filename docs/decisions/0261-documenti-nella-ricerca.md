# 0261 — Documenti per nome nella ricerca

- **Stato:** Approvata; i dettagli sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor ha approvato il piano della ricerca e l'avvio di questa seconda tappa. Le scelte segnate con * sono di chi l'ha realizzata
- **Riferimenti:** [ricerca sopra a ogni finestra](0260-ricerca-sopra-alle-finestre.md), [RustyFiles](../apps/rustyfiles.md), [gestore delle applicazioni](../apps/gestore-delle-applicazioni.md)

## Contesto

La ricerca con Sistema+Spazio trovava applicazioni, impostazioni e comandi. Per un documento bisognava aprire RustyFiles e cercare lì.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa trova | File e cartelle dei Documenti dell'utente con il testo nel nome, senza badare ad accenti e maiuscole. Non il contenuto, i nomi nascosti, i collegamenti, i dati delle applicazioni e i dischi esterni | È ciò che l'utente vede in RustyFiles |
| Come | Legge le cartelle al momento, in un thread a parte. I nomi letti restano in memoria finché il pannello è aperto*, fino a 100.000 | Sul disco non c'è un indice da proteggere e aggiornare. Ogni lettera continua il lavoro della precedente |
| Ordine | Prima il nome uguale al testo, poi chi inizia così, poi chi ha una parola che inizia così, poi gli altri. A parità, i più vicini alla cartella principale* | Il file cercato è quasi sempre tra i primi |
| Posto | Un gruppo in fondo, dopo i comandi* | Arrivano dopo gli altri risultati: in fondo non spostano ciò che si sta per scegliere. Il piano li metteva prima dei comandi |
| Quanti | Cinque*, poi «Mostra tutti», che ripete la ricerca in RustyFiles | Il pannello resta breve |
| Che cosa si apre | Una cartella in RustyFiles, un'immagine JPEG o PNG in RustyPhotos. Ogni altro file in RustyFiles, scelto nella sua cartella e con l'anteprima | NOVA OS non ha ancora programmi per gli altri tipi |
| RustyFiles già aperto | Usa una scheda che mostra già quella cartella, o ne apre una nuova. Una domanda aperta aspetta prima la risposta | Chi stava lavorando non perde il suo posto |
| Senza RustyFiles | I documenti non si cercano | Non si potrebbero aprire |

## Permessi

La scrivania chiede al gestore delle applicazioni di mostrare un documento (richiesta 17) o di cercare un testo (richiesta 18). Il gestore accetta solo percorsi di file e cartelle che esistono dentro ai documenti dell'utente: rifiuta quelli assoluti, quelli con `..` e i collegamenti. RustyFiles riceve l'indicazione come argomento all'avvio, o come messaggio se è già aperto, ed è la stessa strada del [Cestino nel dock](0265-dock-in-tre-parti.md).

La scrivania poteva già leggere i documenti. Non usa la rete e non conserva ciò che si cerca.

## Misure

Con 10.000 file in circa 560 cartelle:

| Dove | Prima ricerca dopo l'apertura del pannello | Lettere successive |
|---|---|---|
| Linux, stesso codice di lettura | Da 7 a 17 ms | Non misurate |
| QEMU senza accelerazione | Da 4 a 5 secondi | Meno di 0,1 secondi |

Nel frattempo applicazioni, impostazioni e comandi compaiono subito, e si può continuare a scrivere. QEMU senza accelerazione è molto più lento di un computer vero, su cui non è ancora misurata.

## Alternative

- **Un indice sul disco.** Immediato anche con moltissimi file, ma va aggiornato a ogni modifica, occupa spazio e contiene i nomi di tutti i documenti. Può servire per cercare nel testo, che è un lavoro a parte.
- **I documenti prima dei comandi**, come nel piano: i comandi si sposterebbero quando arrivano.
- **Aprire RustyFiles sulla cartella senza scegliere il file.** Più semplice, ma il file andrebbe cercato di nuovo.

## Conseguenze

- Un documento creato mentre il pannello è aperto si trova alla ricerca successiva.
- Un percorso oltre 1000 byte si conta ma non si elenca: si trova in RustyFiles.
- `nova-ui` contiene la scelta dell'icona di un file, che RustyFiles e la scrivania condividono.

## Verifica

Su Linux, prove di `nova-desktop`, `rusty-files` e `nova-app-protocol`. In QEMU lo scenario `ricerca-documenti`: tre utenti, tre temi, testo al 150%, tastiera, mouse e tocco, confrontando ogni punto dello schermo. Su un computer fisico non è ancora provata.
