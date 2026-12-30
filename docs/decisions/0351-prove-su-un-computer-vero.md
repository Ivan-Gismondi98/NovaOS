# 0351 — Prove su un computer vero dalla chiavetta

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** nessuno, per ora. Il responsabile del progetto ha chiesto di preparare la chiavetta per il portatile di prova; quando scriverla lo decide lui
- **Riferimenti:** Fasi 3-7, 16 e 19 della roadmap; decisioni [0164](0164-creazione-della-chiavetta.md) e [0276](0276-messaggi-del-kernel-sullo-schermo.md)

## Contesto

NOVA OS non è mai partito su un computer fisico. Molte voci dell'avanzamento riguardano parti che non si vedono usando la scrivania, come memoria, thread e isolamento: in QEMU le verificano gli scenari, che finora su un computer vero non si potevano eseguire. Inoltre la chiavetta non conteneva NOVA Browser.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Prove del kernel | Una terza voce nel menu della chiavetta, «Prove di questo computer», esegue le stesse dodici prove degli scenari | Il kernel le contiene già. Non servono strumenti sul computer |
| Dischi | Nessun driver e nessun programma del sistema viene avviato | Le prove non possono toccare i dischi interni |
| Esito | Una schermata da fotografare, che non si chiude. Un errore ferma le prove e resta visibile | Molti portatili non hanno una porta seriale |
| Fine della prova | `computer-vero` non scrive sulla porta che chiude QEMU; `computer`, uguale nel resto, è lo scenario automatico | In un computer vero quella porta potrebbe appartenere a un dispositivo |
| NOVA Browser | `cargo nova usb` lo aggiunge se il computer che la prepara ha già compilato il motore; altrimenti lo dice e crea la chiavetta senza | È un pacchetto a parte, da un'ora di compilazione |
| Dove sta il browser | Tra i dati, come ogni applicazione installata. L'installazione vi crea solo cartelle, quindi il comando prepara quel volume con `mkfs.ext4` e lo mette al posto dell'altro | Il volume del sistema resta uguale con e senza browser. Il programma di installazione, che scrive sui dischi veri, non cambia |
| Programmi per Linux | Il componente che li esegue è sempre nel volume del sistema della chiavetta | Senza, né il browser né le applicazioni di RustyStore partirebbero |

## Alternative escluse

- **Un'immagine separata per le prove:** una seconda chiavetta da preparare, e il rischio di provare un kernel diverso.
- **Prove dentro la scrivania:** alcune controllano ogni pagina di memoria o fermano tutti i processori, e vogliono il computer per sé.

## Conseguenze

- La chiavetta contiene il programma di prova, meno di 2 MB. Il sistema normale non lo avvia.
- Una voce diventa completa solo dopo la prova vera, con un documento che dice su quale computer.
