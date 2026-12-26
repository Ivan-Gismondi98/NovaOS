# 0067 — Collocazione della compatibilità Linux

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 6.6 e 15; REV16, cap. 4 (Fase 14B) e questione S-03

## Contesto

Un programma per Linux chiama il kernel con l'istruzione `syscall`, con numeri e regole che NOVA OS non ha. La REV16 chiede di decidere dove tradurle, con prove, senza dare a questi programmi accesso diretto al kernel né privilegi ereditati.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Traduzione | **In un programma nello stesso processo di quello Linux** | Il kernel resta piccolo. Un errore nella traduzione danneggia solo quel processo, che ha già soltanto le risorse concesse |
| | Nel kernel | Centinaia di chiamate esposte a programmi non fidati, con i privilegi più alti |
| | In un processo separato | Più isolamento, ma due cambi di processo per ogni chiamata |
| | Macchina virtuale con un kernel Linux | Quasi tutto funziona, ma serve includere un sistema intero in C; resta possibile in seguito |
| Consegna di `syscall` | **Il processore la rifiuta, il kernel riprende il programma nella funzione che la traduce** | `syscall` resta spenta: nessun nuovo ingresso nel kernel da difendere |
| | Riscrivere le istruzioni nel programma | Fragile con codice generato durante l'esecuzione |
| Prima ABI | **x86-64, programmi statici da riga di comando** | È il primo livello previsto; si provano senza librerie esterne |
| Memoria | **Indirizzi scelti dal programma solo in un'area riservata, solo per chi è avviato apposta** | I programmi per Linux chiedono indirizzi precisi e cambiano i permessi delle pagine |

## Decisione

Il kernel aggiunge tre chiamate, descritte in [Processi](../kernel/processi.md#programmi-di-altri-sistemi): `PlaceMemory`, `ProtectMemory` e `RedirectCalls`. Non conosce Linux: numeri, file e segnali riguardano solo il programma di traduzione, che si potrà non installare.

La Fase 14B procede così:

1. supporto nel kernel, con prove di isolamento;
2. programma di traduzione e primi eseguibili statici: memoria, output, tempo, uscita;
3. file, cartelle, flussi, argomenti e processi;
4. thread, librerie dinamiche e rete;
5. pacchetti Linux distinti da quelli nativi, permessi e matrice pubblica dei programmi provati.

## Conseguenze

- Una chiamata non supportata restituirà un errore definito e comparirà nel registro.
- Anche il codice Linux può chiamare direttamente NOVA OS: non è un problema, perché il processo possiede solo gli handle ricevuti.
- La memoria insieme scrivibile ed eseguibile resta vietata. Alcuni compilatori che generano codice durante l'esecuzione non funzioneranno.
- Ogni `syscall` costa quanto un errore del processore: più di quanto costa su Linux.

## Verifica

`cargo nova run --scenario linux`: un programma Rust ordinario per Linux, vedere [Programmi per Linux](../compat/programmi-linux.md).

`cargo nova run --scenario servizi`: mille chiamate tradotte, indirizzi e permessi errati, uso da un programma non autorizzato.
