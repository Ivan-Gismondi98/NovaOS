# 0116 — Lettura di exFAT

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** decisione [0114](0114-dischi-esterni.md)

## Contesto

Le chiavette e le schede oltre i 32 GB si vendono quasi sempre in exFAT, e NOVA OS non le apriva.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Codice | **Scritto per NOVA, nella libreria di FAT** | La lettura dei blocchi è la stessa, e il servizio dei file non cambia |
| | Una libreria esistente | Un'altra dipendenza esposta a dischi ostili, per un formato piccolo |
| Uso | **Solo lettura** | Come FAT, non ha un registro delle modifiche |
| Volumi di prova | **Creati da uno strumento nostro e controllati da `fsck.exfat`** | mtools non conosce exFAT, e Linux copia i file solo dopo aver montato il volume, da amministratore |

## Decisione

Come descritto in [Filesystem](../storage/filesystem.md#fat-ed-exfat).

## Conseguenze

- Il formato è pubblicato da Microsoft. **I diritti sui brevetti vanno verificati prima di distribuire NOVA OS**, insieme alle altre licenze.
- Con `exfatprogs` assente le prove usano gli stessi volumi, ma senza il controllo indipendente.
- Resta fuori la variante con due tabelle dei blocchi, che i computer non usano.

## Verifica

Prove di `storage/nova-fat` e `tools/nova-exfat-image` su Linux; scenario `dischi-esterni` in QEMU.
