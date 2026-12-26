# 0072 — Segnali dei programmi Linux

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** REV16, cap. 4 (Fase 14B); decisioni [0067](0067-programmi-linux.md), [0069](0069-thread-dei-programmi-linux.md) e [0071](0071-copia-dei-processi-linux.md)

## Contesto

I programmi per Linux usano i segnali per interrompere un'attesa, chiudersi in ordine o sapere che un altro programma è finito. NOVA OS ha soltanto messaggi ed eventi, che nessuno può imporre a un programma: solo chi lo ha avviato può fermarlo.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Dove realizzarli | **Nel traduttore, senza modifiche al kernel** | Il kernel resta senza alcuna nozione di Linux |
| | Nel kernel, che interrompe il thread | Raggiungerebbe anche chi calcola senza chiamare il sistema, ma aggiungerebbe al kernel un modo di modificare i registri di un thread |
| Quando inizia la funzione | **Alla fine di una chiamata o durante un'attesa** | Basta alle librerie C, alle shell e ai servizi, che chiamano spesso il sistema |
| Tra due processi | **Una pagina con contatori e un evento, solo tra chi avvia e chi è avviato** | Invii mai in attesa e senza messaggi che si accumulano. Nessun processo ne raggiunge altri |
| | Messaggi su un canale | Se nessuno li legge il canale si riempie, e chi invia dovrebbe attendere o perderli |
| Segnale che termina | **Chi lo invia ferma il processo, se il destinatario non lo riceve, ignora o blocca** | Vale anche per un programma che non risponde. Il destinatario comunica nella pagina quali segnali lo terminano |

## Conseguenze

- Un programma avviato può inviare segnali a chi lo ha avviato, come su Linux, ma solo a lui e solo se anche questo è un programma per Linux.
- Un processo ostile può alterare la pagina in comune: al massimo rifiuta di chiudersi in ordine, e `SIGKILL` lo ferma comunque.
- Gli errori del processore, come un accesso vietato, terminano ancora il programma. Riceverli in una funzione richiede il kernel, e serve soprattutto ai programmi che compilano codice durante l'esecuzione: da valutare con la decisione sul codice generato.

## Verifica

`cargo nova run --scenario linux-segnali`, `linux-shell` e `linux-thread`. Il funzionamento è in [Programmi per Linux](../compat/programmi-linux.md#segnali).
