# 0225 — RustyStore, la finestra degli archivi

- **Stato:** Presa durante la delega della notte del 27 dicembre, da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** decisioni [0064](0064-archivi-di-pacchetti.md) e [0241](0241-applicazioni-da-un-file.md)

## Contesto

Archivi firmati, dipendenze e aggiornamenti funzionavano già, ma solo nei programmi di prova. Dalle Impostazioni si installa un singolo file. Il server ufficiale di NOVA OS e chi ne custodirà la chiave non sono ancora decisi.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Archivi iniziali | Nessuno | Indicarne uno vorrebbe dire scegliere server e chiave, che spettano al responsabile del progetto |
| Come si aggiunge un archivio | Indirizzo e chiave, scritti a mano | La chiave deve arrivare da una strada diversa dalla rete non cifrata. Accettare la prima che il server presenta non proteggerebbe da chi la sostituisce |
| Di chi sono gli archivi | Di ogni utente | Aggiungerne uno non cambia nulla per gli altri: per installare serve comunque un amministratore |
| Quando serve la password | A ogni installazione o gruppo di aggiornamenti | Il programma non conserva l'autorizzazione: chi trova il computer acceso non può installare |
| Da dove arriva un'applicazione presente in più archivi | Si mostra in ognuno, con la sua firma. Un aggiornamento conta una volta sola | Nessun archivio ha la precedenza senza che l'utente lo sappia |
| Stesso nome, altro autore | Si vede, ma non si installa | Sostituirebbe un'applicazione di cui l'utente si fida |
| Rimozione | Resta nelle Impostazioni | Lì ci sono anche le applicazioni installate da un file |
| Annullamento | `install` chiede a ogni parte scaricata se continuare | Il servizio elimina ciò che era arrivato |

Le applicazioni aperte insieme passano da 21 a 20: il nuovo canale verso il servizio di identità occupa uno dei 64 posti che il gestore può attendere.

## Alternative

- **Una pagina delle Impostazioni.** Le Impostazioni non hanno la rete, e gestiscono ciò che è più delicato: è meglio che non leggano dati da un server.
- **Accettare la chiave offerta dal server al primo contatto.** Più comodo, ma chi controlla la rete in quel momento controllerebbe anche ogni aggiornamento.
- **Aggiornamenti automatici.** Servono un permesso duraturo e una regola su chi lo concede: una decisione a parte.

## Conseguenze

- RustyStore riceve un canale verso il servizio di identità, come le Impostazioni. Senza una password può solo sapere chi sta usando il computer.
- I nomi dei permessi per l'utente sono ora nella libreria `nova-permissions`, usata da entrambi.
- Con un archivio ufficiale basterà offrirne indirizzo e chiave.

## Verifica

Vedi [RustyStore](../apps/rustystore.md#prove).
