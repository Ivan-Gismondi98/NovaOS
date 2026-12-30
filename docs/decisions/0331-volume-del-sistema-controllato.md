# 0331 — Volume del sistema controllato mentre si legge

- **Stato:** Da rivedere: scelta con la delega notturna del 30 dicembre 2026
- **Data:** 30 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** specifica, cap. 10.3; [versioni del sistema](0065-versioni-del-sistema.md), [volume in sola lettura](0080-volume-del-sistema-in-sola-lettura.md), [avvio protetto](0280-avvio-protetto.md)

## Contesto

Con Secure Boot ogni passaggio dell'avvio controlla il successivo, fino al kernel e ai programmi caricati con esso. Servizi e applicazioni si leggono dopo, dal volume del sistema, che nessuno controllava: chi lo modificava con il computer spento cambiava il sistema.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Quando si controlla | **A ogni lettura, un blocco alla volta** | Costa solo per ciò che si usa, e vale anche se il disco cambia in seguito |
| | Tutto il volume all'avvio | Con un sistema di 1 GiB fa aspettare diversi secondi, e poi il disco non si controlla più |
| | La firma di ogni programma | Lascia fuori nomi, cartelle, configurazioni e tutto ciò che il filesystem descrive |
| Dove stanno le impronte | **Alla fine del volume stesso** | Nessuna partizione in più, e l'immagine firmata non cambia formato |
| | Un file caricato da Limine | Nel protocollo di avvio non c'è posto per altri file, e quelli previsti sono programmi |
| Da dove viene la fiducia | **Una sola impronta nella configurazione di avvio** | Con Secure Boot la configurazione è già protetta. È lo stesso schema di `dm-verity` di Linux |
| | La firma dell'immagine da cui viene la versione | L'intestazione firmata non resta sul disco, e la chiave sta nel volume da controllare |
| Chi controlla | **Il servizio dei file** | È il solo che legge il volume, ed è caricato con il kernel |
| | Il driver del disco | Dovrebbe conoscere i volumi, e legge anche per altri |

## Decisione

- Il volume è diviso in blocchi da 64 KiB. Dopo il contenuto c'è l'elenco delle loro impronte SHA-256.
- La configurazione di avvio contiene `sistema=<blocchi>:<impronta dell'elenco>`. La scrive chi prepara la versione, prima della firma.
- `nova-system` la consegna al gestore dei volumi, e questo al servizio dei file, che controlla l'elenco e poi ogni blocco prima di usarlo. Il codice è in `storage/nova-sealed-volume`, senza `unsafe` e provato su Linux.
- Si controlla la copia in memoria che poi si usa, non il disco: chi cambiasse il disco tra il controllo e l'uso non otterrebbe nulla. Restano in memoria gli ultimi 8 blocchi, 512 KiB.
- Un blocco che non corrisponde non si può leggere. Il registro ne scrive il numero.
- Se il disco contiene due versioni e l'impronta manca o non è valida, il sistema non parte. Così non si può dimenticare.

SHA-256 e la libreria `sha2` erano già usate per immagini e pacchetti. Nessuna dipendenza nuova.

## Conseguenze

- **Senza Secure Boot è un controllo contro i guasti, non contro chi attacca**: chi può scrivere sul disco può cambiare anche la configurazione di avvio. Le versioni non sono ancora firmate per Secure Boot, perché manca la chiave definitiva.
- Una versione in prova con il volume alterato non viene confermata, e il computer torna a quella precedente. Se era già confermata, dopo cinque tentativi il sistema rinuncia e il computer va riparato con il supporto.
- Un blocco alterato che all'avvio non serve si scopre quando qualcuno lo legge: quel file non si apre.
- I dischi con un solo volume, usati in molte prove, non hanno impronte: lì il sistema si può scrivere.
- I dischi già installati si aggiornano come prima: ogni versione porta la propria configurazione.
- Restano scoperti i dati, che non sono cifrati né firmati, e lo stato che dice quale versione avviare.

## Verifica

Su Linux: volume intatto letto in ogni posizione, un bit cambiato all'inizio, a metà e alla fine di un blocco, elenco alterato, volume di un'altra versione, volume troncato, impronte scritte male.

In QEMU lo scenario `avvio-protetto` cambia un byte nel programma di un servizio e poi uno nell'elenco, con tutte le firme valide: in entrambi i casi la versione non viene confermata. Poi il disco intatto si avvia fino in fondo. Tutti gli scenari con due versioni, compresi installazione, aggiornamento e chiavetta, usano un volume controllato.
