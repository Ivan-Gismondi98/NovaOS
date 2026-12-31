# 0400 — Cambio della frase e riparazione dei documenti cifrati

- **Stato:** Piano approvato, dettagli da rivedere
- **Data:** 31 dicembre 2026
- **Approvata da:** Responsabile del progetto, 30 dicembre 2026: quarta tappa del piano di cifratura del disco. I dettagli sono presi per delega
- **Riferimenti:** [formato](0354-disco-cifrato-luks2.md), [chiave in un processo a parte](0355-chiave-del-disco-in-un-processo.md), [installazione](0357-installazione-cifrata.md), [volumi cifrati](../storage/volumi-cifrati.md)

## Contesto

Dopo l'installazione la frase non si poteva cambiare, nemmeno sapendo che qualcun altro l'aveva letta. Se il disco si rovinava, il supporto non poteva né copiare né correggere i documenti cifrati. RustySecurity non sapeva dire se il disco è cifrato.

## Alternative

| Dove si cambia la frase | Vantaggi | Svantaggi |
|---|---|---|
| Nelle Impostazioni | È il posto in cui la si cerca | Provare una frase richiede fino a 256 MiB, già assegnati alla sessione. Serve un servizio nuovo che scriva sulle chiavi mentre il disco è in uso |
| **Nella schermata dell'accensione** | La memoria è libera, il disco non è in uso, e la frase si scrive già lì. Nessun privilegio nuovo | Serve riaccendere il computer |

## Decisione

- **La schermata che chiede la frase ha «Cambia la frase».** Chiede quella attuale e due volte quella nuova, con le stesse regole dell'installazione, poi apre i dati.
- **Al posto di quella attuale si può scrivere la chiave di recupero.** In quel caso si toglie la frase dimenticata. La chiave di recupero resta sempre valida.
- **Una frase nuova non può essere scritta come una chiave di recupero:** non si saprebbe più quale delle due togliere.
- **Un'interruzione non chiude mai fuori il proprietario.** Prima si scrive e si rilegge la chiave nuova in un posto libero, poi le due intestazioni, e solo alla fine si cancella quella vecchia. A ogni istante vale la frase di prima o quella di dopo.
- **Il processo che prova soltanto una frase riceve il disco in sola lettura.** Solo quello che la cambia può scrivere, e finisce subito dopo.
- **Si cambiano solo i volumi creati da NOVA OS.** Un disco preparato da un altro programma può contenere altro nella descrizione, che andrebbe perso.
- **Il supporto di riparazione chiede la frase, o la chiave di recupero,** e da quel momento copia, controlla e corregge i documenti cifrati come gli altri. Sul disco restano cifrati. La chiave resta in memoria finché il computer non si riavvia o il disco non cambia.
- **Chi copia su un disco USB legge che lì i documenti non saranno cifrati.**
- **RustySecurity dice se il disco è cifrato.** Lo chiede al programma che ha avviato il sistema.

## Conseguenze

- Chi aveva copiato il disco prima del cambio apre quella copia con la frase vecchia: per rimediare va reinstallato il sistema. La chiave dei dati infatti non cambia.
- Un SSD può conservare per un po' una copia della chiave cancellata, dove solo il suo controller la vede.
- La chiave di recupero non si può ancora cambiare: la libreria lo sa fare, manca la schermata.
- La cifratura resta sperimentale finché un esperto non la esamina.

## Verifica

- `installazione-cifrata`, in QEMU: dopo una frase sbagliata una persona cambia la frase, e i dati si aprono. Alla fine la frase vecchia non li apre più, quella nuova e la chiave di recupero sì.
- `riparazione-cifrata`, in QEMU: un disco con i documenti cifrati ha perso tabella, stato, sistema e la mappa dello spazio libero. Una persona sbaglia la frase, poi scrive la chiave di recupero, copia i documenti su una chiavetta, li corregge e reinstalla il sistema. I documenti restano cifrati e la frase non cambia.
- Su Linux: il cambio interrotto a ogni scrittura, confrontato con `cryptsetup`, e molti cambi di seguito.
