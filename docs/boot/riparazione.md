# Riparazione

`boot/nova-recovery` esamina un disco con NOVA OS e lo rimette in funzione senza perdere i dati. Le scelte e i motivi sono nelle decisioni [0081](../decisions/0081-riparazione.md) e [0169](../decisions/0169-controllo-ext4.md).

Si usa dal [supporto di installazione](supporto.md), quando il sistema sul disco non è in esecuzione. L'utente la segue con una [finestra](supporto.md#riparazione-guidata). Tutto è stato provato solo con dischi simulati e in QEMU.

## Esame

L'esame legge soltanto. Riporta:

- se la prima copia della tabella delle partizioni è danneggiata;
- quale versione è attiva, oppure che lo stato delle versioni è illeggibile;
- se si può tornare alla versione precedente;
- se il filesystem dei dati si può aprire.

A parte si può chiedere il [controllo completo dei dati](../storage/controllo-ext4.md), che legge ogni file e cartella. Se trova danni irrecuperabili, elenca i [file che si perderebbero](../storage/controllo-ext4.md#ciò-che-si-perderebbe), e può [copiare su un altro disco](../storage/controllo-ext4.md#recupero-su-un-altro-disco) tutto ciò che si legge ancora. Le parti irrecuperabili si [eliminano](../storage/controllo-ext4.md#eliminazione-con-conferma) solo dopo una conferma per ogni file.

Ogni versione si può anche confrontare con l'immagine firmata da cui proviene: il [volume del sistema](versioni-del-sistema.md#disco) non cambia mai durante l'uso, quindi ogni differenza è un'alterazione.

## Riparazioni

| Riparazione | Effetto | Quando |
|---|---|---|
| Documenti, solo se si chiede | Li copia su un altro disco, leggendo soltanto | In qualunque situazione, anche prima delle altre |
| Tabella delle partizioni | La ricostruisce dalla seconda copia | Prima di ogni altra, se è danneggiata. Mai se il disco usa ora un altro formato |
| Versione precedente | La rende attiva. Quella attuale resta sul disco | Se in passato ha completato un avvio |
| Dati | Corregge il filesystem senza eliminare nulla, oppure non scrive | Se il controllo trova solo danni di questo tipo |
| Dati irrecuperabili | Elimina ciò che è perso di un solo file o cartella | Dopo la conferma dell'utente per quel file. Mai da sola |
| Reinstallazione | Riscrive programma di scelta e sistema da un'immagine firmata, di qualunque versione | Sempre |

La reinstallazione usa il posto della versione non attiva, che diventa attiva solo alla fine. Se lo stato è illeggibile usa il primo posto e ricrea lo stato.

Ogni riparazione ripete l'esame e si rifiuta se il disco è cambiato. Dopo un'interruzione si può ripetere.

## Prove

Su Linux: tabella, stato, avvio e sistema danneggiati, anche insieme; immagini non firmate; un'interruzione a ogni scrittura.

In QEMU, `recupero`: il disco ha anche i dati danneggiati, che si riparano prima di reinstallare. Un file viene anche copiato su un secondo disco e confrontato con l'originale. `riparazione`: un disco appena installato perde tabella, stato, programma di scelta e sistema, poi viene riparato e si avvia. I dati restano identici. `riparazione-guidata`: le stesse correzioni, scelte da una persona con il mouse.

## Limiti attuali

- Una versione meno recente può non saper leggere dati scritti da quella successiva.
- Se nei dati un file è irrecuperabile non si ripara nulla: si [copiano su un altro disco](supporto.md#copiare-i-documenti) i file leggibili, poi si eliminano le parti perse con una conferma per ogni file, oppure si usa una [copia di sicurezza](../storage/copie-di-sicurezza.md).
- Le applicazioni installate, che stanno tra i dati, non vengono controllate.
- Il programma di scelta della versione non è firmato.
