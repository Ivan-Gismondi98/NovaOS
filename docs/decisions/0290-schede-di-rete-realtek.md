# 0290 — Schede di rete Realtek

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 29 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** Fase 10 della roadmap; decisioni [0033](0033-schede-di-rete.md) e [0181](0181-schede-di-rete-intel.md)

## Contesto

Le schede Realtek sono tra le più diffuse nei computer fissi e portatili con porta di rete, compresi quelli non recenti. NOVA OS riconosceva solo la scheda virtuale e due modelli Intel.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Programma | Lo stesso driver delle altre schede, con i registri in `drivers/nova-realtek-ethernet` | Protocollo e sicurezza non cambiano |
| Modelli | RTL8111, 8168 e 8411, RTL8101 e 8106, RTL8169 e 8110, 8139C+ | Condividono la forma delle code. Il modello esatto si legge dalla scheda |
| Microcodice | Non si carica nulla | I file del produttore non sono in Rust e hanno una licenza propria |
| Collegamento | La scheda lo stabilisce da sola, come predisposta dal firmware | Le regolazioni fini di ogni revisione si potranno aggiungere se una scheda vera le richiede |
| Avvisi | MSI se la scheda lo offre, altrimenti un controllo ogni millisecondo durante l'uso e ogni 10 a riposo | Il kernel non gestisce le linee di interrupt condivise |

I valori dei registri vengono dalle descrizioni pubbliche del produttore e sono stati confrontati con quelli usati dai driver di Linux. Nessun codice è stato copiato.

## Conseguenze

- Un modello che il driver non conosce viene lasciato fermo.
- I modelli da 2,5 Gb/s (RTL8125) hanno registri diversi e non sono supportati.
- **QEMU simula solo la 8139C+.** Le altre famiglie sono provate su Linux con registri simulati, quindi vanno considerate da verificare su un computer vero.

## Verifica

Prove di `drivers/nova-realtek-ethernet` su Linux; scenario `rete-realtek` in QEMU, con le stesse prove delle altre schede.
