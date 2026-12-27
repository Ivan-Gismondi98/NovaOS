# 0156 — Domanda sui permessi al primo avvio

- **Stato:** Piano approvato; dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** [permessi delle applicazioni](../services/permessi.md)

## Contesto

Il servizio dei permessi sa quali risorse vanno chieste, ma nessuno le chiedeva: un'applicazione partiva senza, e l'utente doveva concederle nelle Impostazioni.

## Decisione

Chiede **la scrivania, prima di avviare l'applicazione**.

| Tema | Scelta | Motivo |
|---|---|---|
| Quando | Prima dell'avvio, solo ciò che non è ancora deciso | L'applicazione non è in esecuzione: non può coprire o imitare la domanda |
| Quante | Una risorsa per volta, con il motivo del manifesto | Un unico «consenti tutto» si accetta senza leggere |
| Risposte | Non consentire, fino all'uscita, sempre | Sono le durate già previste dal servizio |
| Focus | Sulla risposta che nega | Un Invio distratto non deve concedere |
| Attesa | Una risposta entro 500 ms non vale | Un doppio clic risponderebbe anche alla domanda seguente |
| Chi non risponde | L'applicazione non si avvia, e la domanda si ripete | Non aver scelto non è un rifiuto |
| Chi rifiuta | L'applicazione si avvia senza quel permesso | Un rifiuto non deve impedire di usarla |
| Risorse non ancora disponibili | Non si chiedono | La risposta non avrebbe effetto |
| Servizio dei permessi fermo | L'applicazione non si avvia, e un avviso lo dice | Non si sa che cosa le spetta |

## Alternative

- **Chiedere quando l'applicazione usa la risorsa.** L'utente capirebbe meglio il motivo, ma i canali si consegnano all'avvio: andrebbero cambiati i protocolli di rete, audio e finestre. Si può aggiungere in seguito.
- **Una finestra unica con tutti i permessi.** Più rapida, ma spinge ad accettare tutto.

## Conseguenze

- La scrivania può registrare le scelte dell'utente. Lo faceva già il gestore delle applicazioni per suo conto: non riceve nuovi canali.
- Se la scrivania si interrompe durante la domanda, l'applicazione non parte e la domanda si ripete.
- Il motivo è scritto da chi ha creato l'applicazione, e il sistema non può garantire che sia vero.

## Verifica

Su Linux: ordine delle domande, focus, risposte troppo rapide, rinuncia, servizio fermo, permesso solo per la sessione. In QEMU, scenario `primo-avvio`: due utenti con mouse, tocco e tastiera, e controllo delle scelte rimaste sul disco.
