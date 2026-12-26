# 0080 — Volume del sistema in sola lettura

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** REV6, cap. 4; decisioni [0065](0065-versioni-del-sistema.md) e [0079](0079-installazione-su-disco.md)

## Contesto

Servizi e programmi del sistema cambiano solo con un aggiornamento, che scrive in un altro posto. Il volume in uso era però scrivibile: le cartelle si aprivano in sola lettura, ma il servizio dei file aggiornava comunque alcuni dati del filesystem. Così non si poteva più confrontare con l'immagine firmata, controllo che serve al ripristino.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi lo garantisce | **Il driver del disco** | Vale anche se il servizio dei file ha un difetto |
| | Il servizio dei file | Un suo errore basterebbe ad alterare il sistema |
| Come si chiede | **Un canale già ottenuto rinuncia a scrivere, per sempre** | Ogni programma può ridurre ciò che consegna ad altri, senza nuovi privilegi |
| | Un permesso nella richiesta di una parte | Obbliga a cambiare il formato della richiesta |

## Conseguenze

- Con due versioni sul disco, tutto ciò che si scrive deve stare tra i dati.
- Sui dischi con un solo volume, usati nelle prove, non cambia nulla.
- L'aggiornamento non ne risente: scrive nelle partizioni dell'altra versione.

## Verifica

Scenari `disco`, `volumi` e `installazione`: nell'ultimo il volume, dopo l'uso, viene confrontato con quello dell'immagine firmata.
