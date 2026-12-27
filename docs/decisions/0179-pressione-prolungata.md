# 0179 — Pressione prolungata a scelta

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** REV17, cap. 4 e 6; REV19, cap. 3.3; decisione [0130](0130-gesti-scelti-dall-utente.md)

## Contesto

Tenere premuto per tre secondi il dock o la barra apre Edit Mode. La specifica chiede di poter cambiare durata e azione, o di spegnerla.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove vale | Sul dock e sulla barra, con mouse e tocco | Sono i soli componenti che oggi rispondono a una pressione prolungata |
| Operazioni | Nessuna, Edit Mode, Applicazioni, panoramica, Notifiche, Controlli rapidi, Impostazioni | A una pressione si arriva anche per errore: nessuna chiude o elimina qualcosa |
| Durata | Da 0,5 a 10 secondi, inizialmente 3 | Sotto mezzo secondo si confonderebbe con un clic |
| Durata delle pressioni | Continua a moltiplicarla | È una scelta di accessibilità e prevale |
| Quanti gradi | Uno solo | Più azioni sullo stesso punto richiedono un anello che mostri il grado raggiunto, che non c'è ancora |

## Conseguenze

- Chi assegna un'altra operazione apre Edit Mode con il clic destro, dal menu dell'utente o con Sistema+E.
- Il cambio di profilo riporta la pressione al valore iniziale, come per i gesti.
- Dentro un'applicazione la pressione resta dell'applicazione.

## Verifica

Su Linux: valori ammessi, durata adattata, file, scrivania e pagina delle Impostazioni. In QEMU, scenario `gesti`: `mario` assegna le Applicazioni e tenendo premuto il dock con un dito virtuale apre il launcher; la scelta è sul disco dopo lo spegnimento. Lo scenario `disposizione` prova che il valore iniziale apre ancora Edit Mode.
