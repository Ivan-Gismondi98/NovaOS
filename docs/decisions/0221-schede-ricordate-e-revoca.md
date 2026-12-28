# 0221 — Schede ricordate e revoca

- **Stato:** Approvata; i dettagli indicati sotto sono scelti per delega, da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor, responsabile del progetto, con il piano sulle schede collegate a computer acceso
- **Riferimenti:** decisioni [0194](0194-autorizzazione-thunderbolt.md) e [0220](0220-schede-in-attesa.md); [Autorizzazione delle schede](../drivers/autorizzazione-delle-schede.md)

## Contesto

Il piano approvato prevede «Autorizza sempre», con un elenco delle schede ricordate, e una revoca immediata: un disco in uso si chiude in sicurezza e, se non risponde entro 10 secondi, si spegne dopo un avviso sui dati non salvati. Una scheda senza numero di serie si può autorizzare solo per una volta. Questa è la seconda di tre tappe.

## Decisione

1. Una scheda si riconosce dal **numero di serie PCI Express** e da produttore, modello e tipo di tutti i suoi dispositivi. Se cambia qualcosa, si chiede di nuovo.
2. L'elenco è un file di testo nel volume dei dati, che solo il programma iniziale legge e scrive. Prima si conserva l'autorizzazione, poi si attiva la scheda.
3. La revoca toglie la scheda dall'elenco, chiude i suoi dischi rendendo permanenti le modifiche, ferma i driver e solo allora la dichiara ferma.
4. Dopo 10 secondi una chiusura non riuscita diventa visibile. La scheda si ferma lo stesso soltanto se l'utente lo chiede.

## Scelte per delega

| Tema | Scelta | Motivo |
|---|---|---|
| Elenco danneggiato | Vale come vuoto, e si registra | Una riga che non si capisce non deve autorizzare nulla |
| Due schede collegate con lo stesso numero di serie | Nessuna delle due si riconosce da sola | Una delle due imita l'altra, o il numero non distingue |
| Revoca che non si può scrivere sul disco | La scheda si ferma, e l'errore lo dice | Al prossimo avvio potrebbe riattivarsi: l'utente deve saperlo |
| Fermare una scheda bloccata | Senza un'altra password | L'amministratore ha già chiesto la revoca |
| Disco del sistema | Non si può revocare | Il computer si fermerebbe |
| Schede ricordate | 64 al massimo | Basta per un computer, e limita il file |

## Conseguenze

- Il numero di serie lo dichiara la scheda e si può imitare. Evita domande ripetute, non dimostra chi l'ha costruita: per questo l'isolamento della memoria resta obbligatorio anche per le schede ricordate.
- Il gestore dei volumi esterni sa a quale scheda appartiene ogni disco, compresi quelli dietro un controller USB.
- La finestra manca ancora: anche questa tappa va unita insieme alla terza.

## Verifica

Vedere [Prove](../drivers/autorizzazione-delle-schede.md#prove).
