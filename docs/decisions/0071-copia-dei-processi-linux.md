# 0071 — Copia dei processi Linux

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** REV16, cap. 4 (Fase 14B); decisioni [0068](0068-processi-dei-programmi-linux.md) e [0070](0070-librerie-e-memoria-dei-programmi-linux.md)

> La copia immediata è stata sostituita dalle pagine in comune: decisione [0128](0128-memoria-al-primo-uso.md).

## Contesto

Le shell e molti servizi per Linux usano `fork`, che duplica il processo in esecuzione. NOVA OS avvia soltanto programmi, e il nuovo processo non ha mai nulla di chi lo avvia, tranne ciò che riceve.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi copia | **Il kernel copia solo l'area a indirizzi scelti, il traduttore il resto** | Un'opzione in più in una chiamata esistente. Il kernel non duplica handle, thread o altra memoria |
| | Il traduttore, con memoria condivisa | Nessuna modifica al kernel, ma occuperebbe anche le pagine solo prenotate, e servirebbe il doppio della memoria |
| | `fork` completo nel kernel | Duplicherebbe anche i permessi, contro il modello di NOVA OS: ogni programma ha solo ciò che riceve |
| Quando | **Subito** | Semplice e prevedibile: le pagine sono contate dall'inizio |
| | Alla prima modifica, con pagine in comune | Più veloce con programmi grandi. Richiede di contare chi usa ogni pagina: da valutare con misure |
| File aperti | **Riaperti nella stessa posizione, come per un nuovo programma** | La posizione poi non è in comune: due processi che scrivono insieme nello stesso file, senza aggiungere in fondo, si sovrascrivono |

## Conseguenze

- Il nuovo processo può avere solo ciò che ha chi lo crea: le stesse cartelle e gli stessi flussi, e pagine sottratte alle sue.
- La copia può contenere solo una parte delle modifiche fatte nello stesso momento da altri thread. Anche su Linux un programma con più thread può contare solo su ciò che protegge con i propri blocchi.

## Verifica

`cargo nova run --scenario linux-shell`, `linux` e `servizi`. Il funzionamento è in [Programmi per Linux](../compat/programmi-linux.md) e [Processi](../kernel/processi.md#programmi-di-altri-sistemi).
