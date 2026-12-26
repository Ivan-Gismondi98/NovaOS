# Riparazione

`boot/nova-recovery` esamina un disco con NOVA OS e lo rimette in funzione senza toccare i dati. Le scelte e i motivi sono nella [decisione 0081](../decisions/0081-riparazione.md).

Si usa dal [supporto di installazione](supporto.md), quando il sistema sul disco non è in esecuzione. **Non esiste ancora il programma per l'utente:** tutto è stato provato solo con dischi simulati e in QEMU.

## Esame

L'esame legge soltanto. Riporta:

- se la prima copia della tabella delle partizioni è danneggiata;
- quale versione è attiva, oppure che lo stato delle versioni è illeggibile;
- se si può tornare alla versione precedente;
- se il filesystem dei dati si può aprire.

Ogni versione si può anche confrontare con l'immagine firmata da cui proviene: il [volume del sistema](versioni-del-sistema.md#disco) non cambia mai durante l'uso, quindi ogni differenza è un'alterazione.

## Riparazioni

| Riparazione | Effetto | Quando |
|---|---|---|
| Tabella delle partizioni | La ricostruisce dalla seconda copia | Prima di ogni altra, se è danneggiata. Mai se il disco usa ora un altro formato |
| Versione precedente | La rende attiva. Quella attuale resta sul disco | Se in passato ha completato un avvio |
| Reinstallazione | Riscrive programma di scelta e sistema da un'immagine firmata, di qualunque versione | Sempre |

La reinstallazione usa il posto della versione non attiva, che diventa attiva solo alla fine. Se lo stato è illeggibile usa il primo posto e ricrea lo stato.

Ogni riparazione ripete l'esame e si rifiuta se il disco è cambiato. Dopo un'interruzione si può ripetere.

## Prove

Su Linux: tabella, stato, avvio e sistema danneggiati, anche insieme; immagini non firmate; un'interruzione a ogni scrittura.

In QEMU, `riparazione`: un disco appena installato perde tabella, stato, programma di scelta e sistema, poi viene riparato e si avvia. I dati restano identici.

## Limiti attuali

- Una versione meno recente può non saper leggere dati scritti da quella successiva.
- Il filesystem dei dati non si ripara: se è danneggiato, serve una [copia di sicurezza](../storage/copie-di-sicurezza.md).
- Le applicazioni installate, che stanno tra i dati, non vengono controllate.
- Il programma di scelta della versione non è firmato.
