# 0171 — Spegnimento dello schermo

- **Stato:** Presa dall'autore durante la delega della notte. I 15 minuti sono confermati; il resto è da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Il Señor il 28 dicembre 2026, solo per i 15 minuti iniziali
- **Riferimenti:** specifica, Fase 13; aggiorna la decisione [0134](0134-accesso-e-blocco.md)

## Contesto

Lo schermo si bloccava dopo dieci minuti senza usare il computer, ma restava acceso.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Quando | Dopo 1, 5, 10, 15 o 30 minuti, oppure mai. All'inizio 15 | Gli stessi tempi del blocco, un po' più tardi |
| Di chi è | Di ogni utente. Nella schermata di accesso vale il valore iniziale | Come il blocco |
| Rapporto con il blocco | Sono indipendenti | Un ospite non può bloccare lo schermo, ma spegnerlo sì |
| Come | Il servizio grafico stacca l'immagine da ogni schermo | Basta ciò che i driver sanno già fare |
| Chi lo riaccende | Qualsiasi tasto, movimento o tocco, che non arriva alle finestre | Chi preme non vede ancora che cosa |
| Programmi | Continuano a lavorare e a disegnare | Al ritorno l'immagine è già giusta |

## Alternative

- **Solo dopo il blocco.** Più semplice da spiegare, ma escluderebbe ospiti e utenti che non lo usano.
- **Schermo nero disegnato dal servizio.** Il monitor resterebbe acceso.

## Conseguenze

- Durante un film senza toccare nulla lo schermo si spegne. Servirà una richiesta delle applicazioni, con le prime che riproducono video.
- Un monitor può impiegare qualche secondo a riaccendersi.
- Con il solo schermo del firmware l'immagine diventa nera, ma il monitor resta acceso: quel driver non può spegnerlo.

## Verifica

Su Linux: tempi e ritorno. In QEMU, scenario `inattivita`: la scheda virtuale non mostra più nulla, un tasto riporta la schermata di blocco e non scrive nella password. Lo spegnimento di un monitor vero va provato su un computer fisico.
