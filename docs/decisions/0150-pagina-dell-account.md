# 0150 — Pagina dell'account nelle Impostazioni

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** decisioni [0104](0104-rustysettings-e-applicazioni-del-sistema.md) e [0134](0134-accesso-e-blocco.md); [servizio delle identità](../services/identita.md)

## Contesto

La password serve per entrare e per sbloccare lo schermo, ma non esisteva una schermata per cambiarla.

## Decisione

- Una pagina **Account** mostra nome e tipo di utente e permette di cambiare la propria password, scrivendo quella attuale e due volte quella nuova.
- La password la controlla e la conserva solo il servizio delle identità, con la stessa attesa dopo troppi tentativi usata per l'accesso.
- Le Impostazioni ricevono, dal gestore delle applicazioni, il canale della sessione verso quel servizio. Nessun'altra applicazione lo riceve.
- Un **amministratore**, riscrivendo la propria password, vede gli altri utenti: può crearli, eliminarli, cambiarne il tipo e sostituirne la password. Il permesso scade dopo 5 minuti e finisce cambiando pagina.
- L'ospite non ha una password: la pagina lo dice e non mostra i campi.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Diritti | Tutto il canale della sessione, non uno limitato al cambio della password | Ogni operazione che conta richiede comunque la password, e serve per chiedere il permesso di gestire gli altri |
| Eliminare un utente | I suoi documenti restano sul disco; la domanda lo dice | È il comportamento del servizio. Cancellarli, o darli a qualcuno, è una scelta da fare insieme |
| Sostituire una password | Si perdono i segreti salvati da quell'utente; la domanda lo dice | Solo la password precedente può aprirli |
| Sé stessi | Non compaiono nell'elenco | Non ci si elimina e non ci si toglie il ruolo per sbaglio |
| Gruppi | Non compaiono | Nessuna parte della scrivania li usa ancora |
| Tentativo errato | Si svuota solo la password attuale | È l'unica da riscrivere |
| Cambio di pagina | I campi si svuotano | Una password scritta non resta in una finestra aperta |
| Applicazioni aperte insieme | Da 27 a 26 | Il gestore attende al massimo 64 canali: quello nuovo ne occupa uno, e mancava dal conto quello di RustyFiles verso i dischi |

## Alternative scartate

- **Cambiare la password dalla schermata di blocco.** Chi trova un computer incustodito avrebbe un posto in più in cui provare.
- **Chiedere solo la password nuova.** Basterebbe un momento di distrazione per perdere l'account.

## Verifica

Prove di `rusty-settings` su Linux: campi mancanti, password diverse, tentativo errato, attesa, ospite, servizio assente, gestione degli altri utenti e permesso scaduto. In QEMU lo scenario `impostazioni`: un amministratore crea un utente e ne elimina un altro, poi un utente standard sbaglia la password e la cambia. L'elenco degli utenti e il registro delle operazioni si ritrovano sul disco.
