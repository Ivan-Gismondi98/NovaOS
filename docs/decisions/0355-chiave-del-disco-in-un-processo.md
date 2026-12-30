# 0355 — La chiave del disco in un processo a parte

- **Stato:** Piano approvato, dettagli da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Responsabile del progetto, 30 dicembre 2026: un processo isolato tra il driver del disco e il servizio dei file
- **Riferimenti:** [formato](0354-disco-cifrato-luks2.md), [gestore dei volumi](0024-gestore-dei-volumi.md), [servizio che riparte](../storage/servizio-dei-file.md)

## Contesto

La [decisione 0354](0354-disco-cifrato-luks2.md) legge e scrive volumi cifrati, ma nessun programma la usa. Va deciso chi tiene la chiave mentre il computer è acceso, e che cosa succede quando un disco sparisce o un servizio si interrompe.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Nel driver del disco | Un passaggio in meno | Il driver raggiunge la memoria del disco, ed è uno per tutti i volumi |
| Nel servizio dei file | Nessun processo in più | La chiave starebbe accanto a chi interpreta un filesystem ostile, e si perderebbe a ogni interruzione |
| **In un processo tra i due** | Il servizio dei file non vede la chiave, e può ripartire senza chiedere di nuovo la frase | Una copia dei dati in più a ogni lettura |

## Decisione

- **Un processo per volume.** Riceve solo la partizione e la frase; offre un disco come quello di un driver. Il servizio dei file non sa che i dati sono cifrati.
- **Stesso programma del servizio dei file**, avviato con un compito diverso: i programmi caricati all'avvio sono già il massimo previsto. I due processi non condividono memoria.
- **La frase** passa dal gestore dei volumi, che la inoltra e la cancella. Prova e calcolo avvengono nel processo isolato, senza fermare gli altri volumi. Chi la invia dice quanta memoria concede.
- **Senza la frase** il gestore rifiuta di aprire il volume con un motivo proprio, invece di dichiararlo rovinato.
- **Se il disco sparisce e torna**, la chiave è ancora valida solo se il volume è lo stesso: il processo lo controlla prima di usarlo.
- **Se il processo si interrompe** la chiave è perduta e serve di nuovo la frase. Il gestore lo comunica.
- **Bloccare** un volume fa finire il processo, e non riesce finché qualcuno lo usa.
- I dischi esterni cifrati non si aprono ancora.
- **Istruzioni AES del processore.** I servizi si compilano senza registri vettoriali, e senza quelle istruzioni la cifratura è da sei a dodici volte più lenta. Il kernel conserva già quei registri per ogni programma ([decisione 0052](0052-registri-vettoriali.md)), quindi una piccola libreria, `nova-processor-aes`, le usa in assembly. Dove mancano si usa la libreria `aes`. Compilare tutto il servizio con i registri vettoriali avrebbe richiesto la libreria standard, che i programmi caricati all'avvio non hanno.

## Conseguenze

- Senza volumi cifrati cambia una sola cosa: il gestore legge il primo settore di ogni volume prima di usarlo.
- `nova-processor-aes` è codice nuovo, circa novanta righe di assembly: prima di proporre la cifratura agli utenti va rivisto da un esperto insieme al resto. Si confronta con l'esempio di FIPS 197 e con la libreria `aes`.
- La velocità è nella [pagina dei volumi cifrati](../storage/volumi-cifrati.md#velocità). Manca una misura su un computer fisico.
- La chiave resta in memoria finché il computer è acceso, anche se sospeso.

## Verifica

Scenario `disco-cifrato`: frase sbagliata, memoria insufficiente, volume non cifrato, lettura e scrittura, disco perso e ritrovato senza ripetere la frase, blocco, chiave di recupero. Alla fine Linux controlla il filesystem, e sul disco non si legge il testo dei file. Gli scenari `volumi`, `settori-grandi` e `dischi-esterni` provano che il resto non cambia.
