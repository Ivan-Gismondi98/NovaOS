# 0140 — Pagina dei suoni nelle Impostazioni

- **Stato:** Piano generale S1-S6 approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano dei suoni di sistema
- **Riferimenti:** REV18; decisioni [0059](0059-suoni-di-sistema.md) e [0104](0104-rustysettings-e-applicazioni-del-sistema.md)

## Contesto

NOVA Sound Manager conserva le preferenze di ogni utente, ma le poteva cambiare solo la sessione. Le Impostazioni sono un'applicazione, e un'applicazione non deve poter imitare un avviso del sistema.

## Decisione

Il servizio dei suoni ha un ruolo in più, che la sessione può assegnare con `ShareSettings`: legge e cambia le preferenze di quell'utente e fa ascoltare un suono, ma non segnala eventi e non crea altri canali. Il gestore delle applicazioni lo consegna solo alle Impostazioni.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Un evento cambiato | Si passa a Personalizzato senza chiedere | L'effetto si vede subito, e il profilo di prima resta a un clic |
| Eventi senza origine | Visibili, sotto «Non ancora in uso» | Si possono già scegliere e ascoltare, senza far credere che il sistema li segnali |
| Ascolto | Funziona anche con un evento spento, non in silenzio | Serve per decidere se accenderlo |
| Valori iniziali | Con una conferma | Si perderebbero anche i suoni sostituiti |
| Volume | A passi del 5% | Come la dimensione del testo |
| Suoni sostitutivi | Rimandati alla tappa 13.6; ora presenti, decisione [0205](0205-finestra-per-scegliere-un-file.md) | Serviva la finestra per scegliere un file |

## Alternative scartate

- **Dare alle Impostazioni il canale della sessione.** Potrebbero segnalare qualsiasi evento e creare canali per altri.
- **Un permesso nel manifesto.** Qualsiasi pacchetto potrebbe chiederlo.
- **Nascondere gli eventi non ancora usati.** I suoni forniti sono 40 e devono potersi ascoltare tutti.

## Verifica

Prove di `rusty-settings` su Linux; scenari `impostazioni-suoni` e `permessi`. Il dettaglio è in [Impostazioni](../apps/impostazioni.md#prove).
