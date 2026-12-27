# 0183 — Schede audio Intel HDA

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 13.2; decisioni [0045](0045-schede-audio.md) e [0049](0049-tempo-reale-per-l-audio.md)

## Contesto

NOVA OS suonava solo con la scheda virtuale VirtIO, che in un computer non esiste. Quasi tutti i computer x86 degli ultimi vent'anni hanno invece un controller conforme a Intel High Definition Audio, qualunque sia il produttore. La specifica è pubblica e QEMU ne simula uno.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Schede | **Intel HDA** | Un solo driver per computer di marche diverse, verificabile subito in QEMU |
| | Audio USB | Utile per cuffie e basi, ma non fa suonare il computer da solo |
| Codec | **Percorsi cercati nella descrizione che ogni codec dà di sé** | Vale per tutti, senza elenchi di modelli |
| | Tabelle con le particolarità di ogni computer, come in Linux | Servono per alcuni portatili, ma non si possono provare senza averli |
| Fine del suono | **La scheda continua in silenzio per tre secondi, poi si ferma** | Un flusso HDA non si ferma da solo; ripartire a ogni suono può farne perdere l'inizio |
| Uscite | **Tutte accese insieme, tranne gli altoparlanti quando si collegano le cuffie** | È ciò che ci si aspetta, senza ancora un modo di scegliere |

## Decisione

Come descritto in [Schede audio](../drivers/schede-audio.md#intel-hda).

## Conseguenze

- Alcuni portatili hanno amplificatori o microfoni che richiedono comandi particolari: lì l'audio può mancare o essere debole.
- I microfoni digitali dei portatili recenti passano spesso da un processore separato, che questo driver non usa. Lo stesso vale per l'audio su HDMI.
- A differenza della scheda VirtIO, se un programma è in ritardo si sente una pausa. Lo scenario `audio-hda` controlla quindi che i campioni escano tutti e nell'ordine, senza contare le pause.
- Il volume dell'hardware resta sul livello neutro: lo regola il servizio audio.

## Verifica

Test di `nova-hda`, con codec simulati di cui uno disposto come in un portatile, e lo scenario `audio-hda`. Cuffie, altoparlanti e microfono interni sono provati solo con i codec simulati. Nessuna prova su schede fisiche.
