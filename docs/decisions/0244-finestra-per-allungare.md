# 0244 — Finestra per allungare un volume

- **Stato:** Presa per delega, da rivedere con il responsabile del progetto
- **Data:** 28 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** decisioni [0211](0211-rustydisks.md) e [0223](0223-volumi-ext4-piu-lunghi.md)

## Contesto

Il servizio che ripara i dischi sa allungare un volume ext4. Mancava un modo di chiederlo che facesse vedere il volume e la lunghezza nuova prima di cominciare.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Dove | **In RustyDisks, dopo il controllo** | Il controllo è già obbligatorio, e il servizio è lo stesso |
| | Un programma a parte | Servirà per dividere un disco, che è un altro lavoro |
| Quando compare | **Solo se il volume è integro e dopo di sé ha almeno 8 MiB liberi** | Con meno può non esserci posto per descrivere lo spazio nuovo |
| Lunghezza | **Un cursore, che parte da tutto lo spazio libero** | È la scelta più comune. Si usa anche con la tastiera, e il valore è scritto accanto |
| | Un campo in cui scrivere un numero | Si può aggiungere, se serve una misura precisa |
| Allungamento interrotto | **Il controllo se ne accorge e propone di completarlo** | Altrimenti lo spazio resterebbe occupato ma inutilizzabile, senza che nessuno lo dica |

## Decisione

Come descritto in [RustyDisks](../apps/rustydisks.md#allungare-un-volume).

Per l'ultimo punto il servizio dice, alla fine di ogni esame, se il filesystem è più corto del suo volume e può crescere. Completarlo non cambia la tabella delle partizioni, quindi vale anche per i dischi con una tabella di un formato più vecchio.

## Conseguenze

- La domanda dice che un volume allungato non si può più accorciare: è l'unica parte che non si annulla.
- Un volume fatto altrove più corto della sua partizione si può completare allo stesso modo.

## Verifica

- Su Linux: la finestra con un servizio simulato, compresi rifiuti e disco tolto; il servizio con una partizione già lunga e con un'interruzione, `e2fsck` come giudice.
- Scenario `rustydisks` in QEMU: `mario` allunga un volume scegliendo la lunghezza con il cursore. Alla fine `e2fsck` controlla il volume, che occupa tutta la sua partizione e conserva il suo file.
