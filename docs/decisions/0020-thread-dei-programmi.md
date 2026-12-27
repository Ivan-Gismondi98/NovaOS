# 0020 — Thread dei programmi

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 7; REV16; decisioni [0008](0008-thread-e-scheduler.md) e [0009](0009-processi-e-chiamate.md)

## Contesto

La libreria standard di Rust richiede più thread per programma, attese efficienti e dati propri di ogni thread. Finora un processo aveva un solo thread, e parte del kernel contava su questo.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Stack | **Creato dal kernel**, con una pagina assente sotto | Ogni stack è protetto e un thread può finire senza doverlo liberare mentre lo usa |
| | Fornito dal programma | Un errore toglierebbe la protezione |
| Attesa della fine | **Handle del thread** | Si attende con la stessa chiamata di eventi, canali e processi |
| | Valore in memoria azzerato dal kernel, come in Linux | Una seconda regola per la stessa cosa |
| Attese tra thread | **Sul valore in memoria** (`WaitAddress`, `WakeAddress`) | Senza contesa non serve il kernel; la libreria standard ha già mutex e condizioni costruiti così |
| | Un oggetto del kernel per ogni mutex | Raggiungerebbe presto il limite di 64 oggetti |
| Risvegli | **Tutti quelli di un gruppo di indirizzi** | Nessuna memoria del kernel da riservare; chi non era atteso ricontrolla e torna ad attendere |
| | Un numero preciso di thread | Più efficiente con molta contesa; si può aggiungere senza cambiare i programmi |

## Decisione

Come descritto in [Processi](../kernel/processi.md#thread). Limite di 32 thread per processo. Anche lo stack che il kernel usa per ogni thread aggiunto conta tra le pagine del programma. Dalla decisione [0128](0128-memoria-al-primo-uso.md) lo stack si occupa in parte al primo uso.

## Conseguenze

- Togliere memoria a un programma con più thread richiede di avvisare tutti i processori, quindi costa di più. Chi ha un solo thread non paga nulla.
- Un programma con più thread può ottenere più tempo di processore di uno con un solo thread della stessa classe.
- Il kernel copia la memoria dei programmi sapendo che può cambiare durante la copia: controlla sempre la propria copia.

## Verifica

`cargo nova run --scenario thread-programmi`. La prova fallisce se gli altri processori non vengono avvisati o se il puntatore ai dati del thread non viene ripristinato.
