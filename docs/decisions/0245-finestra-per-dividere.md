# 0245 — Finestra per dividere un disco

- **Stato:** Presa per delega, da rivedere con il responsabile del progetto
- **Data:** 28 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** decisioni [0211](0211-rustydisks.md) e [0244](0244-finestra-per-allungare.md)

## Contesto

Il gestore dei dischi esterni sa già creare ed eliminare volumi, ma nessun programma permetteva di chiederlo.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Dove | **In RustyDisks, con una scelta in alto** | Chi vuole allungare un volume deve spesso prima eliminare quello che lo segue. Corregge la decisione 0244, che pensava a un programma a parte |
| | Un programma a parte | Due nomi e due icone per lavori vicini |
| Chi lavora sul disco | **Il gestore dei dischi esterni, chiamato dalla finestra** | Rifiuta da sé i volumi in uso e gli spazi già occupati |
| | Il servizio di riparazione | Avrebbe un compito in più senza un motivo di sicurezza |
| Prima di eliminare | **Mostrare i nomi nella cartella principale e le copie di sicurezza** | Il nome e la dimensione non bastano per riconoscere un volume |
| | Chiedere di riscrivere il nome | Molti volumi non hanno un nome |
| Conferma | **Scelta che comincia da «Non eliminare»** | È la stessa delle parti irrecuperabili |
| Formato iniziale | **exFAT** | Si legge anche altrove. ext4 si sceglie per le copie di sicurezza |

## Decisione

Come descritto in [RustyDisks](../apps/rustydisks.md#dividere-un-disco).

## Conseguenze

- Per mostrare i nomi, la finestra apre il volume in sola lettura, poi lo chiude. Il permesso che ha già, quello dei dischi esterni, lo consente.
- Un volume che non si apre si può eliminare, ma la finestra dice che il contenuto non è noto.

## Verifica

- Su Linux: la finestra con un servizio simulato, compresi volume in uso, disco tolto e preparazione non riuscita.
- Scenario `rustydisks` in QEMU: `mario` crea un volume exFAT, lo elimina e lo crea di nuovo. Alla fine `fsck.exfat` lo controlla, e il volume che lo precede è intatto.
