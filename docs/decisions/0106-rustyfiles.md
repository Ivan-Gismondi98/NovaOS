# 0106 — RustyFiles

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13 e la sua precisazione sulla protezione dei file
- **Riferimenti:** specifica, Fase 13; REV8, cap. 5; REV15; decisioni [0104](0104-rustysettings-e-applicazioni-del-sistema.md) e [0114](0114-dischi-esterni.md)

## Contesto

Il responsabile del progetto ha chiesto che durante una copia interrotta l'originale resti intatto e la copia non appaia completa, e che tra dischi diversi si elimini l'originale solo dopo aver copiato e verificato. RustyFiles è il primo programma che modifica i documenti dell'utente.

## Decisione

Copie e spostamenti sono una sequenza di passi brevi, separata dalla finestra. Dopo ognuno il disco è in uno stato valido, quindi si può fermare ovunque. La finestra esegue i passi tra un evento e l'altro, senza thread.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Copia | In un nome provvisorio nascosto, poi rinominata | Il nome definitivo compare in un solo passo |
| Verifica | Ogni file viene riletto e confrontato, anche nelle copie semplici | Raddoppia le letture, ma scopre un disco difettoso prima che l'originale serva |
| Cartelle | Compaiono tutte insieme, a copia finita | Una cartella a metà sembrerebbe completa |
| Nome occupato | L'elemento nuovo prende un numero | Nessuna domanda, e nulla si perde |
| Eliminazione | Nel Cestino senza conferma; definitiva solo con conferma | Una domanda a ogni eliminazione si conferma senza leggerla |
| Cestino | Nei documenti, sullo stesso disco | Eliminare e ripristinare sono un solo passo |
| Svuotamento automatico | Nessuno | Decide l'utente |
| Clic | Il primo sceglie, il secondo apre | Uguale con mouse, tocco e tastiera |
| Diritti | Documenti e dischi esterni, consegnati dal gestore | Il resto della cartella personale contiene i dati delle applicazioni |
| Finestre | Una sola, con schede | Due modificherebbero insieme gli stessi file |

## Alternative scartate

- **Un thread per le copie.** Finestra e copia dovrebbero scambiarsi lo stato, e la prova di ogni interruzione sarebbe più difficile.
- **Confronto con un'impronta dei contenuti.** Richiede le stesse letture e una libreria in più.
- **Un permesso nel manifesto.** Un gestore dei file senza documenti non serve a nulla, e il profilo del sistema concederebbe troppo.

## Conseguenze

- `nova-ui` offre alle applicazioni un lavoro a piccoli passi, con `pause` e `work`.
- Gli elenchi dei componenti possono indicare le righe scelte, anche al lettore schermo.
- Le applicazioni che ricevono i documenti vedono anche la cartella `.cestino`.
- Quando i dischi esterni saranno scrivibili, gli spostamenti useranno lo stesso percorso già provato.

## Verifica

Prove di `rusty-files` su Linux e scenario `rustyfiles`. Il dettaglio è in [RustyFiles](../apps/rustyfiles.md#prove).
