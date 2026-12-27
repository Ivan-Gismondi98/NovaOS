# 0189 — Volumi di un disco esterno

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** decisione [0124](0124-preparazione-dei-dischi.md)

## Contesto

Un disco esterno si poteva preparare soltanto intero. Chi vuole tenere sullo stesso disco i file da scambiare, in exFAT, e le copie di sicurezza, in ext4, doveva dividerlo con un altro sistema.

La specifica chiede che nessuna operazione sulle partizioni avvenga senza anteprima, controlli e conferma esplicita.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Operazioni | **Creare un volume nello spazio libero ed eliminarne uno** | Bastano a dividere un disco, e non spostano mai i dati degli altri volumi |
| | Anche ridimensionare e spostare | Un'interruzione può costare tutti i file. Richiede strumenti che oggi mancano per ext4 ed exFAT |
| Dischi | **Solo quelli esterni** | Il disco del sistema si modifica durante l'[installazione](../boot/installazione.md), con un piano da confermare |
| Tabelle | **Solo GPT, con la prima copia intatta** | Quelle precedenti non hanno una seconda copia, che protegge da un'interruzione |
| Chi scrive il volume nuovo | **Un processo che raggiunge solo quella partizione** | Un suo errore non può toccare gli altri volumi. La tabella la cambia il gestore, per ultima |
| Altri volumi in uso | **La richiesta viene rifiutata** | È più semplice da spiegare che cambiare un disco mentre lo si usa |

## Decisione

Come descritto in [Dischi esterni](../storage/dischi-esterni.md#dividere-un-disco).

## Conseguenze

- **Eliminare un volume toglie i suoi file.** I dati restano sul disco finché un altro volume non li sovrascrive, ma NOVA OS non offre un modo per recuperarli.
- Manca l'interfaccia: dovrà mostrare il volume e il suo contenuto, e chiedere conferma.

## Verifica

- Su Linux, tabelle con settori da 512 e 4096 byte, con interruzioni dopo ogni scrittura di un'aggiunta; spazi liberi confrontati con ogni combinazione di partizioni su un disco piccolo.
- Scenario `dischi-esterni` in QEMU: un disco con settori da 4096 byte diviso in tre volumi, poi tolto quello in mezzo. Gli altri due conservano i file e superano `fsck.exfat`.
