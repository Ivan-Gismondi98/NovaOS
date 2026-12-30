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
| Come restano aperti i canali | **Il servizio li invia al gestore dei volumi prima di terminare** | Un canale può trasportarne altri: il kernel ha già tutto ciò che serve |
| | Una copia di ogni canale, sempre pronta | Varrebbe anche per un servizio fermato dal kernel, ma un canale ha un solo possessore per scelta ([0010](0010-handle-e-messaggi.md), [0021](0021-flussi-programmi-e-data.md)) |
| | Il gestore dei volumi in mezzo a ogni richiesta | Rallenta ogni lettura |
| Come si ritrova lo stato | **Una memoria condivisa in cui il servizio annota file aperti, posizioni e blocchi** | Si aggiorna senza chiamate al kernel |
| | Un file sul disco | Lento, e proprio il disco può essere la causa del guasto |
| La richiesta in corso | **Riceve un errore** | Non si sa se è stata eseguita. Ripeterla potrebbe anche interrompere il servizio un'altra volta |
| | Ripeterla | Come sopra |

## Decisione

- Il gestore dei volumi crea per ogni servizio una memoria, e la conserva.
- Il servizio annota nella memoria i file aperti di ogni client.
- Prima di terminare per un errore del disco o per un panic, compresa la memoria esaurita, invia il canale di ogni client e la sua memoria condivisa. Un canale tiene pochi messaggi, quindi i client viaggiano a gruppi, in canali dentro un canale.
- Se il servizio si interrompe, il gestore lo riavvia da solo dopo la breve attesa già prevista, con la stessa memoria e i client ricevuti. Il nuovo servizio riprende i client dov'erano. Chi scrive intanto attende.
- La richiesta che era in corso riceve un errore del dispositivo. Le altre proseguono.
- Ciò che non era ancora permanente è perduto, come dopo uno spegnimento improvviso. In quel caso i file aperti in scrittura danno un errore finché non si riaprono, così chi stava salvando lo sa. Lo stesso vale per i file appena creati, per quelli già eliminati e per quelli bloccati.
- Dopo cinque interruzioni ravvicinate il gestore rinuncia, e i canali si chiudono come prima.

Il nuovo servizio controlla ciò che legge dalla memoria: posti, lunghezze e numeri errati si scartano. Nessuna chiamata nuova al kernel e nessuna dipendenza nuova. I client per volume passano da 511 a 500, perché ognuno occupa due dei 1024 handle del servizio.

## Conseguenze

- **Se è il kernel a fermare il servizio i canali si chiudono come prima**: per esempio per un accesso alla memoria non valido o per lo stack esaurito. Nel codice Rust sicuro sono casi rari.
- **Un programma con più di 64 file aperti su un volume perde il canale come prima**: conservarli tutti richiederebbe 8 MiB per volume.
- Ogni volume in uso occupa circa mezzo MiB in più.
- **I dischi esterni restano come prima**: possono sparire in ogni momento, e chi li usa se lo aspetta.
- Se il disco scompare i canali si chiudono: ritrovare gli stessi file su un disco ricollegato non è sicuro.
- Se a interrompersi è il gestore dei volumi, i file si perdono come prima.
- Durante l'attesa i canali sono del gestore dei volumi, che non li legge. Poteva già aprirne altri.
- `nova-rt` permette a un programma di eseguire una funzione dopo un panic, prima di terminare. Per ora lo usa solo questo servizio.
- `nova-storage` accetta un argomento che lo interrompe dopo un certo numero di richieste. Serve alle prove: lo può dare soltanto chi avvia il servizio, che potrebbe comunque fermarlo.

## Verifica

Su Linux, sulle regole del servizio: file ripresi, creati prima e dopo l'ultimo salvataggio, blocchi, modifica a metà e memoria alterata.

In QEMU, scenario `volumi`: il servizio vero si interrompe due volte mentre un'applicazione usa dei file. La prima volta tutto era salvato: riceve un solo errore, poi legge e scrive con lo stesso canale. La seconda c'erano modifiche recenti: i file in scrittura danno un errore, quello in lettura prosegue. Ciò che è stato salvato si ritrova dopo la chiusura del volume.
