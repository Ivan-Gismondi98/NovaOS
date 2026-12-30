# 0340 — Più applicazioni si installano insieme

- **Stato:** Da rivedere: la richiesta è del responsabile del progetto, i dettagli sono stati scelti durante lo sviluppo
- **Data:** 30 dicembre 2026
- **Approvata da:** La richiesta dal responsabile del progetto; i dettagli sono in attesa
- **Riferimenti:** [installazione dei pacchetti](0061-installazione-dei-pacchetti.md), [RustyStore](0225-rustystore.md)

## Contesto

RustyStore mostrava una sola installazione e intanto non permetteva altro. Il servizio dei pacchetti ne accettava una alla volta: un secondo canale riceveva un rifiuto. Se un servizio non rispondeva in tempo, RustyStore non riusciva più a installare nulla finché non si riapriva.

Il responsabile del progetto chiede di scaricare quante applicazioni vuole nello stesso momento.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Dove stanno i pacchetti in arrivo | **Una cartella provvisoria per ognuno, e un solo passo finale per volta** | Le regole contro le interruzioni restano quelle di prima |
| | Scaricare tutto nella cartella di RustyStore e installare dopo | Ogni pacchetto occuperebbe due volte il disco |
| Quanti insieme | **Quattro, e gli altri in fila** | Ognuno occupa 2 MiB di memoria condivisa e un canale: senza un limite un programma potrebbe esaurirli |
| | Nessun limite | Oltre un certo numero dividono la stessa rete, quindi non finirebbero prima |
| Stesso pacchetto necessario a due applicazioni | **La seconda aspetta la prima e poi non lo scarica** | Un solo scaricamento, e nessuna gara |
| Autorizzazione di chi è in fila | **Usa il canale di un'installazione appena finita** | Il servizio ha pochi canali, e chi aspetta non ne occupa |
| | Un canale per ognuno | Con una decina di richieste gli altri programmi resterebbero senza |

## Decisione

- Il servizio dei pacchetti accetta cinque pacchetti insieme: quattro di RustyStore e uno dalle Impostazioni. Un sesto riceve «occupato».
- Un pacchetto è in `.nuova-N` mentre arriva. Quando è completo e confermato diventa `.nuova`, e da lì vale la stessa sequenza della [decisione 0061](0061-installazione-dei-pacchetti.md). A ogni avvio ciò che resta si elimina.
- Dipendenze, versioni ed editore si controllano di nuovo alla conferma: nel frattempo un altro pacchetto può averli cambiati.
- L'autorizzazione vale ancora 5 minuti, ma ogni parte ricevuta sposta la scadenza. Prima un aggiornamento di molte applicazioni si fermava a metà con una rete lenta.
- RustyStore chiede la password a ogni richiesta e la controlla subito, anche se l'installazione poi aspetta.
- Se un servizio risponde in ritardo RustyStore scarta quella risposta e continua a usare il canale.

## Conseguenze

- Un canale con cui si sta installando può restare valido oltre 5 minuti, finché invia dati. Non può rimuovere applicazioni dopo i 5 minuti.
- Il servizio esegue comunque una richiesta alla volta: due installazioni insieme condividono disco e processore, e si guadagna soprattutto quando la rete è lenta.
- «Aggiorna tutto» resta una sola voce, che installa un aggiornamento dopo l'altro.
- Se il servizio dei pacchetti si ferma del tutto serve ancora uscire e accedere di nuovo. Ora RustyStore lo dice.

## Verifica

Su Linux: cinque pacchetti alternati, uno annullato e uno alterato; la stessa applicazione due volte, con la versione vecchia che arriva dopo; un'interruzione con due pacchetti a metà; la finestra con sei richieste. In QEMU, scenari `pacchetti` e `archivio`.
