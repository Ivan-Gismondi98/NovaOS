# 0276 — Messaggi del kernel sullo schermo

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 29 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** Fasi 2 e 19 della roadmap; decisione [0164](0164-creazione-della-chiavetta.md)

## Contesto

Il kernel scriveva i messaggi solo sulla porta seriale, che i computer comuni non hanno. Su un PC vero un avvio fallito avrebbe mostrato soltanto il logo fermo, senza un motivo.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Avvio normale | Resta il logo, senza testo | L'aspetto approvato non cambia |
| Il kernel si ferma | Lo schermo mostra il motivo e gli ultimi messaggi, in caratteri leggibili in una foto | È il momento in cui servono, e non c'è altro modo di averli |
| Nessun programma usa lo schermo dopo 60 secondi | I messaggi compaiono da soli | Per esempio, il disco del sistema non si trova |
| Messaggi dall'inizio | Parametro `messaggi=schermo` | Per i blocchi che il kernel non riconosce |
| Chiavetta | Un menu di 3 secondi, con una voce che aggiunge quel parametro | Si sceglie senza modificare file. Le altre immagini partono subito, come prima |
| Caratteri | Noto Sans Mono, già convertito in punti: 191 caratteri in 38 KB | Il kernel non interpreta un file di caratteri, un lavoro delicato da fare con i suoi permessi |
| Schermo in uso | Il kernel non scrive più dalla prima immagine del sistema, tranne quando si ferma | Due programmi non disegnano insieme |

## Alternative

- **Un codice QR**, come in altri sistemi. Più compatto, ma richiede un telefono e un servizio che lo interpreti.
- **Mostrare sempre i messaggi.** Più semplice, ma rinuncia alla schermata di avvio.
- **Salvarli solo su disco.** Quando l'avvio fallisce il disco può non essere raggiungibile.

## Conseguenze

- `MapScreen` riceve un argomento in più: con 1 restituisce solo la forma dell'immagine. Il driver dello schermo del firmware prende lo schermo alla prima immagine, non all'avvio.
- Con una scheda grafica che ha un driver proprio l'immagine del firmware scompare: un blocco successivo si legge solo sulla seriale. Oggi vale per la scheda VirtIO delle macchine virtuali.
- Chi è davanti al computer vede indirizzi del kernel e nomi dei dispositivi quando il sistema si ferma. L'avvio dopo gli indirizzi cambiano.
- La chiavetta impiega 3 secondi in più a partire.

## Verifica

Lo scenario `schermo-blocco` fotografa lo schermo di QEMU prima e dopo un blocco e vi cerca, punto per punto, le righe attese. Mai provato su un computer fisico.
