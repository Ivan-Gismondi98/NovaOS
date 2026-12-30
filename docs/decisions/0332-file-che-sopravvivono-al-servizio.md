# 0332 — File aperti che sopravvivono al servizio dei file

- **Stato:** Da rivedere: scelta con la delega notturna del 30 dicembre 2026
- **Data:** 30 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** [servizio dei file](0019-servizio-dei-file.md), [blocchi sui file](0233-blocchi-sui-file.md)

## Contesto

Ogni volume ha un servizio dei file separato. Se si interrompe il gestore dei volumi lo riavvia, ma i canali delle applicazioni si chiudono con lui: finché non si riaprono non possono più salvare. Il 29 dicembre 2026 è successo a un utente vero.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi rimedia | **Il servizio e chi lo avvia** | Le applicazioni non cambiano, comprese quelle per Linux |
| | Ogni applicazione, attraverso `nova-program` | Va ripetuto in ogni libreria, e chi non lo fa perde i file |
| Come restano aperti i canali | **Una coda con una copia di ogni canale, conservata dal gestore dei volumi** | Il kernel ha già le code, e il canale resta anche se il servizio finisce di colpo |
| | Il gestore dei volumi in mezzo a ogni richiesta | Rallenta ogni lettura |
| Come si ritrova lo stato | **Una memoria condivisa in cui il servizio annota file aperti, posizioni e blocchi** | Si aggiorna senza chiamate al kernel |
| | Un file sul disco | Lento, e proprio il disco può essere la causa del guasto |
| La richiesta in corso | **Riceve un errore** | Non si sa se è stata eseguita. Ripeterla potrebbe anche interrompere il servizio un'altra volta |
| | Ripeterla | Come sopra |

## Decisione

- Il gestore dei volumi crea per ogni servizio una memoria e una coda, e le conserva.
- Il servizio mette nella coda il canale di ogni client con la sua memoria condivisa, e annota nella memoria i file aperti.
- Se il servizio si interrompe, il gestore lo riavvia da solo dopo la breve attesa già prevista, con la stessa memoria e la stessa coda. Il nuovo servizio riprende i client dov'erano. Chi scrive intanto attende.
- La richiesta che era in corso riceve un errore del dispositivo. Le altre proseguono.
- Ciò che non era ancora permanente è perduto, come dopo uno spegnimento improvviso. Un file creato o sostituito in quel momento non si può più usare: ogni richiesta riceve un errore, invece di raggiungere un file diverso.
- Dopo cinque interruzioni ravvicinate il gestore rinuncia, e i canali si chiudono come prima.

Il nuovo servizio controlla ciò che legge dalla memoria: posti, lunghezze e numeri errati si scartano. Nessuna chiamata nuova al kernel e nessuna dipendenza nuova.

## Conseguenze

- Ogni volume in uso occupa circa 200 KiB in più.
- **I dischi esterni restano come prima**: possono sparire in ogni momento, e chi li usa se lo aspetta.
- Se il disco scompare i canali si chiudono: ritrovare gli stessi file su un disco ricollegato non è sicuro.
- Se a interrompersi è il gestore dei volumi, i file si perdono come prima.
- Il gestore dei volumi possiede una copia dei canali dei client, ma non li legge. Poteva già aprirne altri.
- `nova-storage` accetta un argomento che lo interrompe dopo un certo numero di richieste. Serve alle prove: lo può dare soltanto chi avvia il servizio, che potrebbe comunque fermarlo.

## Verifica

Su Linux, sulle regole del servizio: file ripresi, creati prima e dopo l'ultimo salvataggio, blocchi, modifica a metà e memoria alterata.

In QEMU, scenario `volumi`: il servizio vero si interrompe con tre file aperti. Un'applicazione riceve un solo errore, poi legge e scrive con lo stesso canale. Il file creato poco prima risulta perduto, e ciò che è stato salvato si ritrova dopo la chiusura del volume.
