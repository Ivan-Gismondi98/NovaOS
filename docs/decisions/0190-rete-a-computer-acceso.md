# 0190 — Schede di rete collegate e tolte a computer acceso

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto
- **Riferimenti:** specifica, cap. 10 e 13; decisioni [0035](0035-collocazione-della-rete.md) e [0185](0185-schede-a-computer-acceso.md)

## Contesto

Il servizio di rete partiva solo se all'avvio c'era una scheda, e terminava quando questa si fermava. Una scheda collegata in seguito serviva solo dopo un riavvio. Toglierla, o riavviarne il driver dopo un guasto, chiudeva le connessioni di tutti i programmi, che dovevano ripartire per usare di nuovo la rete.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Quando la scheda si ferma | **Il servizio continua, come con un cavo scollegato** | I programmi conservano il collegamento al servizio, e una breve interruzione non chiude le connessioni |
| | Il servizio termina e riparte | Era il comportamento precedente |
| Quando ne arriva una | **Si usa se ne manca una** | Chi sta lavorando non cambia rete da un momento all'altro |
| | Si usa sempre l'ultima, come per le cuffie | Le connessioni aperte si perderebbero |
| Computer senza scheda, ma con alloggiamenti | **Il servizio parte comunque** | I programmi già avviati useranno la scheda che arriverà |
| Avviso acustico | **Tacere finché non c'è mai stata una scheda** | Un driver lento farebbe suonare «rete ripristinata» a ogni avvio |

## Decisione

Come descritto in [Servizio di rete](../network/servizio-di-rete.md#schede-collegate-e-tolte).

## Conseguenze

- Con la stessa scheda le connessioni riprendono. Con un'altra di solito la rete assegna un indirizzo diverso, e allora si chiudono.
- Un driver che non segue il protocollo non fa più ripartire il servizio: la scheda si lascia e si richiede, con attese da 0,2 a 20 secondi.
- La scheda nuova non eredita fiducia: la rete torna pubblica finché il suo router non viene riconosciuto.
- Si usa ancora una scheda alla volta.

## Verifica

Test di `nova-net-stack`, scenari `rete` e `schede-a-caldo`. **Provato solo con schede simulate da QEMU.**
