# 0033 — Schede di rete

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 13.2 e 13.3; DO, Fase 10

## Contesto

La Fase 10 comincia da Ethernet. Dischi e generatore di numeri casuali lavorano solo quando qualcuno chiede qualcosa; una scheda di rete riceve pacchetti in ogni momento e ne può ricevere molti insieme. Il protocollo non deve dipendere dalla collocazione dei protocolli TCP/IP, che è una decisione a parte.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Un messaggio per pacchetto | Nessun nuovo meccanismo | Un pacchetto supera i 1024 byte di un messaggio; una chiamata al kernel per ognuno |
| La scheda scrive direttamente nella memoria del client | Nessuna copia | Per cambiare client bisogna ripristinare la scheda; il client può alterare ciò che la scheda sta usando |
| **File in memoria condivisa, con copia nel driver** | Nessuna chiamata al kernel per pacchetto; scheda e client restano separati | Una copia di al massimo 1514 byte |

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Scambio dei pacchetti | Due file di 64 posti in memoria condivisa, con copia | Vedere la tabella precedente |
| Avvisi | Due eventi creati dal driver: ognuno può solo svegliare l'altro | Il driver non attende mai oggetti scelti dal client, che potrebbero bloccarlo |
| Chi crea la memoria | Il driver | Dimensione e diritti sono certi |
| Client | Uno alla volta | Dividere il traffico tra programmi spetta al servizio di rete, non al driver |
| File piene | In arrivo il pacchetto si perde; in uscita il client attende | È il comportamento delle reti: i protocolli superiori lo prevedono |
| Client difettoso | Perde la porta | Il driver non deve fermarsi |
| Base dei driver | `Driver::events` e `Driver::update` per il lavoro che non dipende da richieste | Servirà anche ad altri dispositivi, come audio e USB |

## Conseguenze

- Se un giorno la copia pesasse, si potrà cambiare con una nuova versione del protocollo.
- Il driver non filtra nulla: chi ha la porta va scelto con cura.

## Verifica

Test di `nova-ethernet` e scenario `rete`. Uso e limiti sono in [Schede di rete](../drivers/schede-di-rete.md).
