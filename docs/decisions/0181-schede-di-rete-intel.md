# 0181 — Prime schede di rete fisiche

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 13.2; decisione [0033](0033-schede-di-rete.md)

## Contesto

NOVA OS usava solo la scheda di rete virtuale di QEMU, che in un computer non esiste. Finché non si prova su hardware reale conviene partire da modelli veri che QEMU sa anche simulare: il driver si può verificare subito.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Modelli | **Intel 82574L e 82576** | Vere, PCI Express, simulate da QEMU e con documentazione pubblica |
| | Realtek RTL8111 e RTL8125, Intel I219 e I225 | Più comuni nei computer attuali, ma QEMU non le simula: servono prove su hardware |
| | Intel 82540EM, Realtek 8139 | Simulate, ma sono schede PCI di vent'anni fa |
| Driver | **Lo stesso programma della scheda virtuale, con una parte per ogni famiglia** | Cambia solo il dialogo con la scheda; client, porta e avvisi restano uguali |
| | Un programma per famiglia | Il sistema dovrebbe scegliere tra più driver della stessa categoria |
| Funzioni | **Una coda per direzione, un interrupt, nessun aiuto al processore** | Basta a verificare il driver; il resto si aggiunge misurando |

## Decisione

Come descritto in [Schede di rete](../drivers/schede-di-rete.md).

## Conseguenze

- Ogni driver può dichiarare al massimo quattro modelli: per aggiungerne altri il limite va alzato.
- Il driver non può spegnere il risparmio energetico del collegamento PCI Express (ASPM), che su alcune 82574L vere causa blocchi noti. Il kernel oggi non lo permette ai driver.
- L'82574L e l'82576 usano registri simili a molte schede Intel successive, che si potranno aggiungere quando ci sarà un computer su cui provarle.

## Verifica

Test di `nova-intel-ethernet` e scenari `rete-intel` e `rete-intel-server`. Con entrambe le schede è riuscito anche lo scenario `permessi`, che scollega il cavo. Nessuna prova su schede fisiche.
