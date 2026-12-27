# 0138 — RustyFiles scrive sui dischi esterni

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13 e la sua precisazione sulla protezione dei file
- **Riferimenti:** decisioni [0106](0106-rustyfiles.md), [0114](0114-dischi-esterni.md), [0123](0123-scrittura-fat-exfat.md), [0124](0124-preparazione-dei-dischi.md) e [0125](0125-nome-dei-volumi-e-modifiche-perse.md)

## Contesto

RustyFiles apriva i dischi esterni in sola lettura e ne mostrava la dimensione al posto del nome. Ora il sistema sa scrivere su FAT, exFAT ed ext4, e conosce il nome dei volumi. Un disco esterno si può togliere in ogni momento, anche senza avvisare il sistema.

## Decisione

Un disco resta aperto in sola lettura mentre lo si guarda. RustyFiles lo apre in scrittura solo per il tempo di un'azione, poi lo chiude, attende che tutto sia permanente e torna alla sola lettura.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Rimozione | Nessun pulsante «Espelli»: alla fine di ogni azione compare «Ora puoi togliere il disco» | L'espulsione si dimentica; così tra un'azione e l'altra il disco è sempre al sicuro |
| Eliminazione | Definitiva, con conferma | Il Cestino è su un altro disco. Uno sul disco esterno viaggerebbe con lui, e altri vedrebbero ciò che si credeva eliminato |
| Annulla | Solo per nuovi nomi e spostamenti dentro lo stesso disco. Le altre azioni sui dischi esterni svuotano l'elenco | Annullarle richiederebbe un Cestino o una nuova copia. Senza svuotarlo, «Annulla» agirebbe su un'azione precedente |
| Disco tolto troppo presto | RustyFiles avvisa che gli ultimi file possono mancare | Lo rileva il gestore dei dischi |
| Copie rimaste incomplete | Eliminate alla prima copia successiva nella stessa cartella | Hanno un nome che le dichiara incomplete, e aprire un disco non deve modificarlo |
| Disco che si può solo leggere | Lo si scopre alla prima azione; da allora i comandi sono spenti | Il formato NTFS si riconosce solo aprendo il disco |
| Nome | Quello scritto sul disco, altrimenti la dimensione | È il nome che l'utente ha scelto |

Preparare un disco, dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Quali dischi | Solo quelli di cui il sistema non legge nulla | Chi ha un disco con dei file non trova il comando per cancellarlo |
| Che cosa si dice prima | Che può contenere dati cifrati o di un altro sistema, non solo che è vuoto | Un disco illeggibile per NOVA OS può essere prezioso |
| Conferma | Una domanda con nome e dimensione del disco; Invio da solo non cancella | Non si può annullare |
| Formato | Sempre exFAT | È quello che si scambia con altri computer. ext4 serve solo alle copie di sicurezza, che lo chiederanno da sé |

## Alternative scartate

- **Tenere il disco aperto in scrittura mentre lo si guarda.** Toglierlo sarebbe rischioso anche senza aver cambiato nulla, e le copie di sicurezza non potrebbero usarlo.
- **Un pulsante «Espelli».** Si può aggiungere, ma non può essere l'unica protezione.

## Conseguenze

- Ogni azione costa una chiusura e due aperture del volume.
- Se un altro programma sta usando il disco, RustyFiles lo dice e non lo modifica.
- Un disco preparato non ha ancora un nome: compare con la sua dimensione.

## Verifica

Prove di `rusty-files` su Linux e scenario `rustyfiles`. Il dettaglio è in [RustyFiles](../apps/rustyfiles.md#prove).
