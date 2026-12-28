# 0218 — Nuove versioni del sistema installate da un file

- **Stato:** Scelte prese durante la delega della notte del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** decisioni [0065](0065-versioni-del-sistema.md), [0066](0066-installazione-delle-versioni.md), [0119](0119-ricerca-delle-versioni.md) e [0205](0205-finestra-per-scegliere-un-file.md), che completa

## Contesto

Il sistema sa installare una nuova versione accanto a quella in uso e tornare indietro se non parte. L'utente non aveva però modo di farlo. Il server da cui scaricarle non è ancora deciso, quindi la ricerca in rete non si può offrire.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove | Pagina «Aggiornamenti» delle Impostazioni | I Controlli rapidi dicono già quale versione è in uso e quale è pronta |
| Da dove arriva | Un file `.nova` scelto nella finestra di sistema, anche da una chiavetta | Non serve un server, e le Impostazioni non vedono i documenti |
| Chi | Un amministratore, che riscrive la password | Vale per tutti gli utenti del computer |
| Che cosa si controlla | Lo fa il servizio degli aggiornamenti: firma, versione più recente, impronta di ogni parte | Le Impostazioni non hanno alcun potere sul sistema |
| Mentre copia | Il computer resta utilizzabile, anche cambiando pagina. Chiudere le Impostazioni annulla | Una versione incompleta non si può avviare |
| Riavvio | Lo sceglie l'utente dal proprio menu | Nessun lavoro interrotto |
| Se la versione non parte | La pagina dice che il computer è tornato a quella precedente | L'utente deve saperlo |

### File grandi

La finestra per scegliere un file ne consegnava una copia in memoria, fino a 64 MiB. Una versione completa è più grande. Un'applicazione può ora chiedere il file **a parti**: la finestra si chiude, e il suo programma ne legge 1 MiB alla volta finché l'applicazione ne ha bisogno. L'applicazione continua a non ricevere la cartella né il file aperto.

Il file può cambiare durante la lettura. Chi lo usa deve controllarlo, come fa il servizio degli aggiornamenti.

## Alternative

- **Una cartella controllata da sola.** Più comoda, ma un file arrivato da chiunque farebbe comparire una proposta di aggiornamento.
- **Riavviare subito alla fine.** Più semplice da capire, ma potrebbe far perdere del lavoro.

## Conseguenze

- Il servizio degli aggiornamenti offre alla sessione altri canali con gli stessi diritti (`Share`): il gestore delle applicazioni ne dà uno alle Impostazioni.
- Finché un file è scelto, un'altra applicazione non può aprire la stessa finestra di sistema.

La ricerca in rete è arrivata dopo, con le decisioni [0235](0235-ricerca-giornaliera.md) e [0253](0253-domanda-e-avviso-sulle-nuove-versioni.md).

## Verifica

Su Linux, prove di `rusty-settings`, `nova-file-chooser` e `nova-file-choice`. In QEMU lo scenario `impostazioni-aggiornamenti`: due file rifiutati, uno rovinato e uno con la firma alterata, una versione installata, il riavvio e la conferma. Alla fine Linux controlla lo stato delle versioni e il registro.
