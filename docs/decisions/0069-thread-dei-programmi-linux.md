# 0069 — Thread dei programmi Linux

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** REV16, cap. 4 (Fase 14B); decisioni [0067](0067-programmi-linux.md) e [0068](0068-processi-dei-programmi-linux.md)

## Contesto

Le librerie C creano i thread con `clone` e ne coordinano il lavoro con `futex`. Il traduttore gestiva una chiamata alla volta e attendeva al suo interno: con più thread, uno in attesa avrebbe fermato gli altri.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Thread | **Uno di NOVA OS per ognuno del programma** | Li distribuisce il kernel tra i processori, con i limiti già esistenti |
| | Più thread del programma su uno solo di NOVA OS | Un'attesa li fermerebbe tutti |
| Stato del traduttore | **Un solo blocco, lasciato durante le attese** | Regole semplici da verificare. Le chiamate brevi si susseguono, il codice del programma procede insieme |
| | Un blocco per file, memoria e processi | Più veloce con molte chiamate, ma richiede un ordine tra i blocchi. Da valutare con misure |
| Chiamate in attesa | **Si ripetono da capo dopo ogni attesa** | Nel frattempo un altro thread può aver chiuso il file o tolto la memoria: ogni controllo va rifatto |
| `futex` | **Code nel traduttore** | Servono lo spostamento tra indirizzi e i gruppi, che il kernel non offre. Resta tutto nel processo |
| `execve` con più thread | **Errore** | Gli altri dovrebbero sparire, e un thread di NOVA OS finisce solo da sé. Dopo `vfork` funziona sempre |

## Conseguenze

- Ogni thread usa 64 KiB in più, per lo stack delle sue chiamate.
- Mentre un programma ne avvia un altro, le chiamate degli altri thread attendono.
- Gli stack predefiniti, da 2 MiB in Rust e fino a 8 in altri programmi, occupano solo ciò che si usa: vedere la decisione [0070](0070-librerie-e-memoria-dei-programmi-linux.md).
- `sched_getaffinity` indica ancora un processore: i programmi che ne ricavano il numero di thread ne creano uno.

## Verifica

`cargo nova run --scenario linux-thread`. Il funzionamento è in [Programmi per Linux](../compat/programmi-linux.md).
