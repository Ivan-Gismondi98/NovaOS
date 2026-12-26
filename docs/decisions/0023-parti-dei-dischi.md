# 0023 — Parti dei dischi

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** roadmap, Fase 8; decisioni [0015](0015-dispositivi-a-blocchi.md) e [0019](0019-servizio-dei-file.md)

## Contesto

Un disco può avere più partizioni, usate da servizi diversi. Finora chi usava un disco lo raggiungeva tutto: un servizio dei file difettoso, o ingannato da un filesystem costruito apposta, poteva rovinare le partizioni vicine.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi applica il limite | **Il driver del disco** | Controlla già ogni richiesta. Nessun passaggio in più e nessuna copia |
| | Il servizio dei file, da solo | Non protegge da un suo errore: era la situazione precedente |
| | Un programma tra servizio e driver | Raddoppia i messaggi di ogni lettura |
| Come si ottiene | **Un canale nuovo, chiesto da chi ha già il disco** | Come per le cartelle: chi ha un permesso ne può cedere solo una parte |
| | Un comando che restringe il proprio canale | Chi legge le partizioni dovrebbe chiedere un collegamento nuovo per ognuna |

## Decisione

Il driver tiene, per ogni client, la parte del disco che può raggiungere. Una richiesta oltre il limite viene rifiutata come se quei settori non esistessero. Le regole sono in [Dischi](../drivers/dischi.md#parti-di-un-disco).

Il servizio dei file riceve solo la propria partizione e non legge più la tabella delle partizioni.

## Conseguenze

- Ogni parte concessa occupa uno degli otto posti del driver.
- Il driver non sa che cosa sia una partizione: chi la concede deve averne controllato i limiti.
- Lo svuotamento riguarda sempre tutto il disco.

## Verifica

`cargo nova run --scenario disco`. Fallisce se il driver ignora il limite o lo lascia a chi occupa il posto dopo.
