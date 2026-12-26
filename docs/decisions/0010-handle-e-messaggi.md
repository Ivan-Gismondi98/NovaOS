# 0010 — Handle, permessi revocabili e messaggi

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 6.3, 6.5 e 9; DO, cap. 6 (Fasi 5 e 6)

## Contesto

La specifica decide handle con diritti, permessi non falsificabili e revocabili, messaggi limitati con mittente autenticato, scadenze e gestione della chiusura. Lascia aperto il modo di realizzarli.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Handle | Numero di posto più numero di riutilizzo, valido solo nel processo | Un handle vecchio non indica mai un oggetto nuovo |
| Revoca | Ogni handle derivato ricorda quello di origine e ne controlla lo stato a ogni uso | Immediata in tutti i processi, senza cercare le copie |
| Comunicazione | Canali con due capi e code limitate, asincroni | Lo stesso meccanismo serve per richieste, risposte e notifiche; quello sincrono si costruisce sopra |
| Mittente | Identificativo del processo scritto dal kernel | Non falsificabile |
| Versione | Una per la struttura del kernel, una scelta dal servizio | Possono cambiare in momenti diversi |
| Capi dei canali | Non duplicabili | Quando un programma termina, l'altro lo sa subito |
| Canali dentro altri canali | Permessi, tranne i cicli | Un ciclo lascerebbe memoria occupata per sempre |
| Limiti | 64 handle e 64 oggetti per processo, 8 messaggi per coda | Valori iniziali prudenti, da rivedere con l'uso: la [0054](0054-memoria-condivisa-grande.md) porta handle e oggetti a 256 |

La descrizione è in [Handle e messaggi](../kernel/messaggi.md).

## Alternative

- **Messaggi sincroni, come nei microkernel della famiglia L4:** più veloci, ma chi riceve può bloccare chi invia e le notifiche richiedono un secondo meccanismo.
- **Memoria condivisa da subito:** utile per grafica e file, ma il contenuto può cambiare mentre lo si controlla. Si aggiungerà come oggetto separato.
- **Elenco di tutte le copie per la revoca:** richiede di seguire ogni passaggio tra processi.

## Conseguenze

- Ogni uso di un handle percorre la catena delle derivazioni, al massimo 16 passaggi.
- Le chiamate restano provvisorie, come nella [decisione 0009](0009-processi-e-chiamate.md).

## Verifica

Test di `nova-capability` e scenario `messaggi`.
