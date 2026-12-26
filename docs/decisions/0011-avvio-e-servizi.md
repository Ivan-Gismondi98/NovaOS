# 0011 — Avvio di programmi e gestore dei servizi

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 6.7 e 37; DO, cap. 6 (Fase 6)

## Contesto

La Fase 6 chiede servizi sorvegliati fuori dal kernel. La specifica approva un gestore modulare e chiede di evitare riavvii senza fine. Lascia aperto il modello con cui nasce un processo: `fork` ed `exec`, oppure alternative.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Nascita di un processo | Avvio diretto di un programma, senza copiare quello che lo avvia | Il nuovo processo riceve solo ciò che gli viene dato in modo esplicito |
| Diritto di avviare | Handle del programma, il cui contenuto non è modificabile | Chi avvia non può sostituire il programma |
| Risorse | Le pagine si sottraggono a chi avvia | Il limite vale per un intero gruppo di processi |
| Classe di scheduling | Quella di chi avvia | Un programma non può assegnarsi più precedenza |
| Gestore dei servizi | Programma senza privilegi | Un suo errore non compromette il kernel |
| Riavvii | Attesa crescente e rinuncia dopo 5 interruzioni ravvicinate | Evita cicli senza fine e carico inutile |

La descrizione è in [Gestore dei servizi](../services/gestore-dei-servizi.md).

## Alternative

- **`fork` ed `exec`:** familiari, ma la copia eredita tutto, permessi compresi. Serviranno alla compatibilità Linux, che li realizzerà a parte.
- **Gestione dei servizi nel kernel:** meno passaggi, ma più codice con pieni privilegi.

## Conseguenze

- I programmi arrivano oggi come moduli caricati insieme al kernel: mancano ancora i file.
- Un client deve saper ripetere una richiesta interrotta.

## Verifica

Test di `nova-supervision` e scenario `servizi`.
