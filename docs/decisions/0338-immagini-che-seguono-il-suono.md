# 0338 — Le immagini di un film seguono il suono poco per volta

- **Stato:** Da rivedere: correzione di un difetto segnalato dal responsabile del progetto
- **Data:** 30 dicembre 2026
- **Approvata da:** nessuno, ancora
- **Riferimenti:** decisioni [0324](0324-audio-e-video.md) e [0325](0325-film-a-tratti.md)

## Contesto

In una prova con la finestra, su un computer Windows con WSL, i film si vedevano ma andavano a scatti anche a 480p. La stessa versione, senza finestra e senza casse, mostrava circa 30 immagini al secondo.

L'orologio di un film è il suono uscito. Il lettore lo seguiva alla lettera, e tra due notizie avanzava da solo per un decimo di secondo al massimo. Con una scheda che prende il suono a blocchi più lunghi, il film si fermava alla fine di ogni blocco e poi saltava le immagini rimaste indietro.

**È un difetto vero, ma non è dimostrato che sia la causa degli scatti segnalati.** Su quel computer, senza finestra e senza film, il suono esce a blocchi di 14 millesimi, al massimo 20, con rare pause di 81. Con una finestra aperta e un film in corso non è ancora misurato.

## Decisione

- Il tempo avanza con l'orologio del computer. La differenza dal suono si corregge poco per volta, in circa mezzo secondo.
- Se il suono non esce affatto per 700 millesimi, si prosegue senza, come prima.
- Mentre un film va, il motore scrive ogni 20 secondi nel registro quante immagini ha mostrato e quanto tempo ha richiesto ogni pagina: disegno, copia, finestra e attesa più lunga. Non scrive quale sito né quale film.

## Alternative scartate

- **Allungare il decimo di secondo.** Sposta il difetto ai blocchi più lunghi, e fa correre le immagini avanti quando il suono si ferma.
- **Seguire solo l'orologio del computer.** Suono e immagini si allontanerebbero nei film lunghi: i due orologi non vanno mai uguali.

## Conseguenze

- Con blocchi lunghi le immagini precedono o seguono il suono preso dalla scheda di circa mezzo blocco.
- La causa degli scatti resta da trovare, sullo stesso computer e con la finestra: ora il registro dice dove si perde il tempo.

## Verifica

Una scheda simulata che prende 160 millesimi per volta, con un film da 30 immagini al secondo: con il lettore di prima se ne vedevano 98 su 120, e la prova falliva. Ora ne mostra almeno 105, con al massimo 5 attese oltre i 55 millesimi. Con una scheda normale suono e immagini restano entro 50 millesimi, come prima.
