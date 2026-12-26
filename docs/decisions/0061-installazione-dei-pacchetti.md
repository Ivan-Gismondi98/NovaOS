# 0061 — Installazione dei pacchetti

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 14 e 36; roadmap, Fase 14; decisioni [0029](0029-identita.md) e [0060](0060-formato-dei-pacchetti.md)

## Contesto

Finora nessun programma poteva modificare `programmi/applicazioni`. Serve chi installi, aggiorni e rimuova le applicazioni senza dare questo diritto alle sessioni, e senza lasciare applicazioni a metà dopo un'interruzione.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi scrive | **Un servizio, unico ad avere la cartella** | Controlla ogni pacchetto da sé: chi lo invia può essere compromesso |
| | La sessione dell'amministratore | Ogni suo programma potrebbe alterare le applicazioni di tutti |
| Autorizzazione | **Biglietto monouso del servizio di identità, dopo la password** | Il servizio dei pacchetti non vede password e non deve conoscere gli utenti |
| | Il ruolo dell'utente | Un amministratore darebbe il diritto a tutta la propria sessione |
| Identificativo di un'applicazione | **Resta di chi l'ha usato per primo su questo computer, anche dopo la rimozione** | Un'altra persona non può pubblicare un aggiornamento né leggere i dati rimasti |
| | Assegnato da un registro centrale | Serve un ente che oggi non esiste |
| Sostituzione | **Due cartelle scambiate, con una nota sul disco** | Dopo un'interruzione l'applicazione è quella di prima o quella nuova, per intero |
| | File scritti al loro posto | Un'interruzione lascerebbe una mescolanza di versioni |
| Invio | **Memoria condivisa del servizio, con copia privata** | Chi invia non può cambiare i dati dopo il controllo |

## Decisione

Come descritto in [Pacchetti](../apps/pacchetti.md#installazione). Le applicazioni si installano per tutti gli utenti; quelle del singolo utente arriveranno, se serviranno, con il gestore delle applicazioni.

## Conseguenze

- Ogni utente può vedere l'elenco delle applicazioni installate. Solo un amministratore lo modifica.
- Un pacchetto annulla l'altro: si installa una cosa alla volta.
- Versioni precedenti rifiutate: per tornare indietro si rimuove l'applicazione. I dati dell'utente restano.
- Se l'editore perde la chiave, un aggiornamento con una chiave nuova viene rifiutato. La sostituzione delle chiavi va progettata prima di una distribuzione pubblica.
- La sessione si apre anche se il servizio dei pacchetti non funziona.

## Verifica

Prove di `applications/nova-packages`, che interrompono installazione, aggiornamento e rimozione in ogni punto; `cargo nova run --scenario pacchetti`.
