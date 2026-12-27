# 0107 — Notifiche

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13 e la sua precisazione sul blocco dello schermo
- **Riferimenti:** specifica, Fase 13; REV8, cap. 4; decisioni [0076](0076-riservatezza-e-guasti-delle-finestre.md), [0101](0101-preferenze-dell-utente.md) e [0102](0102-barra-dock-e-ripartenza.md)

## Contesto

Un'applicazione deve poter avvisare l'utente senza coprire il suo lavoro, senza prendere la tastiera e senza fingersi un'altra. Il responsabile del progetto ha chiesto che nessuna notifica privata sia accessibile prima dello sblocco.

## Decisione

Le notifiche passano dal servizio grafico, sul canale che ogni applicazione con finestre ha già. Il servizio controlla il diritto, aggiunge il nome e le consegna alla sola scrivania, che decide che cosa mostrare.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Permesso | `notifiche`, automatico per le applicazioni installate | È la regola già in vigore; l'utente può negarlo |
| Senza permesso | La richiesta si ignora, senza chiudere il collegamento | Un'applicazione può non sapere che l'utente l'ha negato |
| Contenuto | Titolo e testo brevi, ripuliti come i titoli delle finestre | Nessuna immagine o carattere che inganni |
| Nome di chi invia | Quello del gestore delle applicazioni | Chi invia non lo può scegliere |
| Conservazione | Solo in memoria, fino alla fine della sessione | Una notifica può contenere cose private |
| Avviso | In basso a destra per 8 secondi, sopra alle finestre, senza prendere la tastiera | Si può continuare a scrivere |
| Troppi avvisi | Tre ogni 30 secondi per ogni programma | Gli altri arrivano solo nell'elenco |
| Elenco | 50 notifiche, 10 per ogni applicazione | Chi ne invia molte non cancella quelle degli altri |
| Non disturbare e Silenzia | Tolgono l'avviso, non la notifica nell'elenco | Nulla si perde |
| Avvisi del sistema | Un'applicazione si è interrotta | L'utente sa perché una finestra è sparita |

## Alternative scartate

- **Un servizio delle notifiche separato.** Ogni applicazione avrebbe un canale in più, e il servizio dovrebbe conoscere finestre e sessione, che il servizio grafico conosce già.
- **Le applicazioni parlano con la scrivania.** Se la scrivania riparte, i canali si perderebbero.
- **Cronologia sul disco.** Resterebbe leggibile dopo l'uscita e nelle copie di sicurezza.

## Conseguenze

- Se la scrivania si interrompe, il servizio conserva fino a 32 notifiche e le consegna a quella nuova. Quelle già nell'elenco si perdono.
- Alla fine della sessione il servizio cancella quelle in attesa.
- Nella tappa 13.9 il componente che blocca lo schermo non riceverà le notifiche: vanno soltanto alla scrivania.
- Un programma senza finestre non può ancora inviarne.

## Verifica

Prove su Linux del protocollo, del gestore delle finestre, delle preferenze e della scrivania; scenario `notifiche` in QEMU. Il dettaglio è in [Scrivania](../apps/scrivania.md#prove).
