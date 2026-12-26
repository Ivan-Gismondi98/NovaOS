# 0078 — Piano di installazione

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 39; REV6, cap. 1 e 3; roadmap, Fase 15; decisione [0065](0065-versioni-del-sistema.md)

## Contesto

La Fase 15 chiede installazione pulita, accanto ad altri sistemi e su un disco separato, con un'anteprima di ciò che si perde e una conferma prima di scrivere.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Anteprima | **Un piano calcolato prima, che poi si applica identico** | Ciò che l'utente conferma è ciò che accade |
| | Testo descrittivo separato dalle operazioni | Potrebbe non corrispondere |
| Disco cambiato dopo l'anteprima | **Non si scrive nulla** | La conferma riguardava un altro contenuto |
| Accanto ad altri sistemi | **Solo nello spazio già libero** | Nessun rischio per i dati altrui |
| | Restringere una partizione | Richiede di modificare filesystem di altri; lo può fare prima il loro sistema |
| Avvio accanto ad altri sistemi | **Partizione EFI propria** | Quella esistente appartiene all'altro sistema, che può svuotarla o riempirla |
| | Aggiungere file a quella esistente | Un solo posto per tutti, ma un errore può impedire l'avvio degli altri |
| Dimensioni | **Doppio del sistema, con un minimo di 256 MiB per l'avvio e 4 GiB per i programmi; il resto ai dati** | Un aggiornamento più grande deve entrare nel posto libero. Sono valori iniziali, da misurare |

## Decisione

Come descritto in [Installazione](../boot/installazione.md).

## Conseguenze

- Per installare accanto a Windows va prima liberato spazio con i suoi strumenti.
- Le voci di avvio del firmware restano da definire: servono sull'hardware reale e richiedono un'autorizzazione esplicita.
- **La libreria non scrive da sola su nessun disco.** Finora è stata provata solo con dischi simulati e immagini vuote.

## Verifica

Prove di `boot/nova-install-plan` e `storage/nova-partition`. Controllo manuale con `sfdisk --verify` 2.39.3 su due immagini da 80 GiB, una vuota e una con altre partizioni: nessun errore, nomi e attributi delle altre conservati.
