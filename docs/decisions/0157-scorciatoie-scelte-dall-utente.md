# 0157 — Scorciatoie scelte dall'utente

- **Stato:** Piano approvato; dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** specifica, REV17, cap. 3 e 8; continua la decisione [0130](0130-gesti-scelti-dall-utente.md)

## Contesto

La REV17 vuole configurabili anche le scorciatoie. Finora si sceglievano soltanto i gesti, e i menu mostravano combinazioni scritte nel codice.

## Decisione

Le Impostazioni hanno la pagina "Tastiera". Le scelte stanno nello stesso file dei gesti.

| Tema | Scelta | Motivo |
|---|---|---|
| Operazioni | Le diciotto che il sistema esegue oggi | Una scorciatoia senza effetto sarebbe una simulazione |
| Quante per operazione | Una | Basta a chi la usa, e l'elenco si legge |
| Tasti da tenere premuti | Sistema, anche con Maiusc o Ctrl, oppure Ctrl+Alt | Ctrl e Alt da soli sono delle applicazioni |
| Combinazione già in uso | Rifiutata, dicendo da chi | Toglierla in silenzio farebbe perdere un'altra operazione |
| Senza scorciatoia | Permesso per tutte | Ognuna si raggiunge anche in un altro modo |
| Combinazioni riservate | Ctrl+Alt+Esc e Ctrl+Alt+Canc | Ripristino e blocco devono funzionare sempre |
| Come si sceglie | Tasti da tenere premuti e un campo per la lettera | Funziona anche con il tocco e con un lettore dello schermo |
| Nei menu | La scorciatoia scelta, riletta a ogni apertura | Un suggerimento sbagliato è peggio di nessuno |

## Alternative

- **Premere la combinazione per registrarla.** Più comodo, ma le scorciatoie del sistema non arrivano alle applicazioni: servirebbe un nuovo permesso per intercettarle. Da valutare in seguito.
- **Un file separato.** Le due modifiche potrebbero contraddirsi: gesti e tasti appartengono allo stesso profilo.

## Conseguenze

- Scegliere un altro profilo toglie anche le scorciatoie cambiate. Il pulsante che ripristina una pagina tocca solo le scelte di quella pagina.
- Gesti e scorciatoie condividono i 1000 byte di un messaggio. Chi cambiasse quasi tutto riceve un avviso.
- Una versione precedente del sistema ignora le righe `tasti`.

## Verifica

Su Linux: scambio di due scorciatoie, combinazioni rifiutate, limite di lunghezza, ripristino separato, testo al 200%. In QEMU, scenario `scorciatoie`.
