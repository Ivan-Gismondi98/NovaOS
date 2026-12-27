# 0175 — Clic sul titolo delle finestre

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** specifica, REV17; decisione [0173](0173-finestre-ridotte-a-icona.md)

## Contesto

Gesti e scorciatoie si riassegnano, i clic no. La REV17 li vuole configurabili, senza operazioni distruttive su ciò che si attiva facilmente.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Clic assegnabili | Doppio clic, clic centrale e clic destro sul titolo | Lì il clic appartiene al sistema: dentro una finestra appartiene all'applicazione |
| Operazioni | Nessuna, ingrandire, ridurre a icona, affiancare a sinistra o a destra | Riguardano la finestra su cui si fa clic e si annullano subito |
| Valori iniziali | Doppio clic ingrandisce, gli altri non fanno nulla | Come prima |
| Clic sinistro | Non si cambia | Porta davanti la finestra e la sposta |
| Chiusura | Non si può assegnare | Un clic si fa anche per errore |
| Dove si salva | Tra i gesti dell'utente, solo se diverso dal valore iniziale | Un altro profilo toglie anche queste modifiche |
| Chi esegue | Il gestore delle finestre, con ciò che riceve dal servizio delle preferenze | L'applicazione non se ne accorge e non serve un permesso |

## Alternative

- **Riassegnare i clic dentro le applicazioni.** Un'applicazione che aspetta un clic destro riceverebbe altro: serve prima un'interfaccia con cui dichiarare le proprie operazioni.
- **Riassegnare la pressione prolungata.** Oggi apre Edit Mode sul dock e sulla barra, e non ha ancora un secondo uso.

## Conseguenze

- Il doppio clic può diventare senza effetto: restano pulsanti, menu e scorciatoie.
- La prima lettura delle preferenze avviene all'accesso: nella schermata di accesso valgono i valori iniziali.

## Verifica

Su Linux: valori errati rifiutati, ritorno al profilo, ogni operazione su una finestra. In QEMU, scenario `gesti`: `mario` sceglie di ridurre a icona con il doppio clic, lo prova sulla finestra delle Impostazioni e la scelta resta sul disco.
