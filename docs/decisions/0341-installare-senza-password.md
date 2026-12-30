# 0341 — Un amministratore può installare senza riscrivere la password

- **Stato:** Da rivedere: la richiesta è del responsabile del progetto, i dettagli sono stati scelti durante lo sviluppo
- **Data:** 30 dicembre 2026
- **Approvata da:** La richiesta dal responsabile del progetto; i dettagli sono in attesa
- **Riferimenti:** [identità](0029-identita.md), [installazione dei pacchetti](0061-installazione-dei-pacchetti.md)
- **Modifica:** la [decisione 0225](0225-rustystore.md), solo dove chiede la password a ogni installazione

## Contesto

RustyStore chiede la password a ogni installazione. Il responsabile del progetto lo trova scomodo e vuole una voce nelle Impostazioni con cui un amministratore possa farne a meno.

La password protegge da due casi: chi usa il computer lasciato aperto, e un programma che agisce a nome dell'utente senza che lo sappia.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Per chi vale | **Per ogni amministratore, che lo sceglie per sé** | Nessuno abbassa la protezione di un altro |
| | Per tutto il computer | Chi non lo sa resterebbe senza |
| All'inizio | **La password si chiede** | Si toglie solo sapendo che cosa cambia |
| Chi conserva la scelta | **Il servizio di identità, che già rilascia i biglietti** | Un programma non può dichiararsi autorizzato |
| | Le preferenze dell'utente | Le può scrivere la sessione, senza password |
| | Il file degli utenti | Una versione precedente del sistema lo rifiuterebbe, e nessuno potrebbe più accedere |
| Che cosa consente | **Solo installare e aggiornare da RustyStore** | È ciò che è stato chiesto |
| | Ogni operazione da amministratore | Comprenderebbe utenti, firewall e versioni del sistema |

## Decisione

- La voce è nelle Impostazioni, pagina «Account», solo per gli amministratori. Cambiarla, in un senso o nell'altro, richiede la password.
- La sessione può allora chiedere un biglietto con uno scopo a parte. Vale una volta, per un minuto, solo per il servizio dei pacchetti, e dà un canale che installa ma non rimuove.
- Il servizio ricontrolla ogni volta che l'utente sia ancora amministratore.
- Le installazioni da un file, dalle Impostazioni, chiedono ancora la password.
- Il registro delle operazioni riporta la scelta, e ogni installazione come prima.

## Conseguenze

- **Chi trova aperta la sessione può installare applicazioni per tutti gli utenti.** La finestra lo dice prima di confermare.
- Anche i programmi del sistema che hanno il canale di identità potrebbero farlo: RustyStore, Impostazioni, RustySecurity e la scrivania. Le applicazioni installate non lo ricevono.
- Restano i controlli su firma, contenuto ed editore, e ogni applicazione chiede ancora i propri permessi a chi la usa.
- Tornando a una versione precedente del sistema il file si ignora, e la password torna a servire.

## Verifica

Su Linux: la pagina delle Impostazioni e RustyStore con servizi finti, anche quando la scelta cambia mentre la finestra è aperta. In QEMU: lo scenario `identita` controlla che la sessione non possa cambiare la scelta, che utenti standard e ospiti restino esclusi e che cosa resta sul disco; lo scenario `pacchetti` che senza password si installi ma non si rimuova.
