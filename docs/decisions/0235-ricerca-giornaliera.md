# 0235 — Ricerca giornaliera delle nuove versioni

- **Stato:** Approvata; i dettagli del programma sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor ha approvato il piano il 28 dicembre 2026: una ricerca al giorno, solo con il consenso, e installazione con la password di un amministratore
- **Riferimenti:** specifica, cap. 16 e questione Q-02; decisioni [0065](0065-versioni-del-sistema.md), [0119](0119-ricerca-delle-versioni.md) e [0234](0234-scaricamento-da-github.md)

## Contesto

NOVA OS sa scaricare e installare una nuova versione, ma nessun programma del sistema la cerca. Cercarla contatta un server, che vede l'indirizzo del computer: serve il consenso.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Chi cerca | `ricerca-aggiornamenti`, un programma della sessione, come le copie automatiche | Il servizio `aggiornamenti`, che scrive sul disco, resta senza rete |
| Che cosa riceve | La rete, senza quella locale, il servizio `aggiornamenti` senza diritti di amministrazione, e una cartella per il proprio stato | Un difetto nel programma non basta a cambiare il sistema |
| Consenso | Finché l'utente non sceglie, nessuna connessione. Un file di stato rovinato equivale a nessuna scelta | Nel dubbio non si contatta nessuno |
| Per chi vale | Per ogni utente, che sceglie per la propria sessione | Non serve un amministratore per spegnerla |
| Quando | Un giorno dopo l'ultima ricerca riuscita. Dopo un errore, da un minuto a un'ora | All'avvio la rete può non essere pronta |
| Ricerca a richiesta | Sempre possibile, anche se quella giornaliera è spenta | La chiede l'utente |
| Installazione | Con un biglietto da amministratore per volta. L'annuncio si scarica di nuovo | Può essere cambiato da quando la versione si è trovata |
| Versione che qui non si è avviata | Non si propone più | Fallirebbe di nuovo |
| Indirizzo e chiave | `programmi/aggiornamenti.txt`, nel volume del sistema in sola lettura | Senza il file la ricerca è assente |

La domanda al primo avvio, la scelta nelle Impostazioni e l'avviso sulla scrivania usano i messaggi di `services/nova-update-search-control`: decisione [0253](0253-domanda-e-avviso-sulle-nuove-versioni.md).

## Alternative

- **Un servizio del sistema, con una scelta sola per il computer.** Cercherebbe anche senza nessuno collegato, ma richiede nuovi diritti e un amministratore per cambiare la scelta.
- **Installare da solo la versione trovata.** Il piano approvato chiede il consenso ogni volta.

## Conseguenze

- Due utenti dello stesso computer cercano ciascuno per conto proprio.
- Chi esce durante uno scaricamento lo interrompe, e si ricomincia da capo.
- Se il servizio della rete si interrompe e riparte, la ricerca riprende alla sessione successiva.
- Oggi `aggiornamenti.txt` manca: nessun computer cerca nulla finché non esiste il repository pubblico.

## Verifica

Su Linux: regole del consenso, attese, stato conservato e messaggi alterati. In QEMU, scenario `aggiornamento-rete`: nessuna ricerca senza consenso, versione trovata, scelta conservata dopo un riavvio del programma, biglietto falso rifiutato, scaricamento interrotto dall'utente, caduta della connessione con ripresa, installazione e avvio della nuova versione. Lì il server sta nella rete locale di QEMU. Nello scenario `impostazioni-ricerca` sta fuori, e la ricerca usa i soli diritti di rete della sessione vera. **Con GitHub non è provata.**
