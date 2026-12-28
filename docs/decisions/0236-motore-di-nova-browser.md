# 0236 — Motore di NOVA Browser in un processo isolato

- **Stato:** Approvata; i dettagli sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor ha approvato il piano della prima tappa il 28 dicembre 2026
- **Riferimenti:** specifica, cap. 22; decisioni [0089](0089-motore-e-nome-del-browser.md) e [0229](0229-servo-in-nova-os.md)

## Contesto

Servo contiene più di 500 librerie, anche in C e C++, e legge pagine scritte da chiunque. Il browser deve poterlo usare senza fidarsene, e continuare quando si interrompe.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa vede il motore | I file del proprio pacchetto, in sola lettura, e una cartella temporanea che si svuota a ogni avvio | Senza la cartella Servo non parte |
| Che cosa non vede | Rete, documenti, servizi, altri programmi | Una pagina che lo violasse resterebbe lì dentro |
| Messaggi | Un formato proprio sull'ingresso e sull'uscita del programma, con un limite per ogni campo | Quello interno di Servo non è stabile e non è pensato per un motore ostile |
| Messaggio non valido | Il motore si chiude e il browser ne avvia un altro | Non c'è modo di sapere che cosa altro sia sbagliato |
| Immagini | Una memoria condivisa, scritta dal motore e copiata dal browser | Quattro MiB per immagine non passano da un canale. La copia evita che cambino mentre si guardano |
| Risorse di una pagina | Il motore le chiede al browser, che le scarica o le rifiuta | La rete resta fuori dal motore |
| Motore fermo | Una domanda ogni 30 secondi di silenzio. Senza risposta per 120, si chiude | La prima immagine può richiedere decine di secondi in QEMU |
| Memoria | 640 MiB al massimo, solo per lui | Superarli chiude il motore, non il browser |
| Thread | Chi avvia un programma può concedergliene più di 32, fino a 128. Il motore ne riceve 96 | Gli altri programmi restano a 32 |
| Totale dei thread | Resta 256 | 512 costerebbero circa 360 KiB, ma il kernel li esamina tutti a ogni scelta. Servono solo con più schede: si decide nella tappa 4 |
| JavaScript | Senza codice generato durante l'esecuzione | Più lento, ma nessuna memoria diventa scrivibile ed eseguibile |
| Risvegli tra thread | Il kernel risveglia solo chi attende quell'indirizzo, e il traduttore uno solo per volta | Prima ne risvegliava altri che tornavano subito ad attendere: con molti thread occupava quasi tutto il tempo |
| Elenco dei caratteri | Preparato nel pacchetto. All'avvio il motore ne corregge la data, che dipende dall'installazione | Senza elenco il motore legge ogni lettera dei caratteri a larghezza fissa: 70 secondi in QEMU |
| Programmi con cui disegna | Senza ottimizzarli, `GALLIVM_PERF=nopt` | Si preparano a ogni avvio: 14 secondi invece di 21 in QEMU, 0,7 invece di 1,1 su Linux |
| Pacchetto | `motore-browser`, preparato da `cargo nova engine` | Non fa parte del sistema |

## Difetti di Servo aggirati

- Un indirizzo chiesto mentre se ne apre un altro si perde senza avviso. Il motore rinuncia al primo e ripete la richiesta.
- Una pagina rifiutata con un errore blocca le successive. Il motore risponde come un server senza contenuto, e resta la pagina precedente.
- Il grassetto dei caratteri variabili resta normale. Il pacchetto contiene caratteri con pesi separati.

## Alternative

- **Un processo di Servo per ogni pagina, con il suo canale interno.** Usa funzioni di Linux che il traduttore non offre.
- **Immagini mostrate senza copiarle.** Più veloce, ma il motore potrebbe cambiarle in quel momento. Si può rivalutare con le misure della finestra.
