# 0081 — Riparazione di un'installazione

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** REV6, cap. 4; roadmap, Fase 15; decisioni [0065](0065-versioni-del-sistema.md), [0079](0079-installazione-su-disco.md) e [0080](0080-volume-del-sistema-in-sola-lettura.md)

## Contesto

Se il sistema non si avvia, l'utente deve poterlo rimettere in funzione da un altro ambiente, con conferme esplicite e senza perdere i propri file.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Come si ripara il sistema | **Reinstallandolo da un'immagine firmata** | Il sistema è un blocco unico e verificabile: non serve capire quale file è rovinato |
| | Sostituire singoli file | Lascerebbe versioni miste |
| Versione da installare | **Qualunque versione firmata** | Chi ripara può aver bisogno di tornare indietro. Gli aggiornamenti normali continuano a rifiutare quelle meno recenti |
| Stato illeggibile | **Si riconoscono le partizioni dalla posizione e dal tipo** | L'installazione le crea sempre nello stesso ordine |
| Dati danneggiati | **Si segnalano soltanto** | Una riparazione automatica del filesystem può peggiorare la situazione |

## Decisione

Come descritto in [Riparazione](../boot/riparazione.md).

## Conseguenze

- L'ambiente di recupero, il programma per l'utente e le conferme restano da realizzare.
- Installare una versione meno recente è possibile a chi ha il disco tra le mani: finché manca Secure Boot, non è una protezione che si perde.

## Verifica

Prove di `boot/nova-recovery`, `boot/nova-boot-slots` e `storage/nova-partition`; `cargo nova run --scenario riparazione`.
