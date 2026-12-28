# NOVA Interaction Engine

Progetto del sistema di interazione. I requisiti stanno nella [REV17](../../NOVA_OS_CLAUDE_CODE_MASTER_SPECIFICATION_REV17.md) e nel cap. 3 della [REV19](../../NOVA_OS_CLAUDE_CODE_MASTER_SPECIFICATION_REV19.md); qui si descrive come realizzarli. **Stato: tappe I1 e I2 completate, con la libreria [`nova-interaction`](../../graphics/nova-interaction/src/lib.rs) e il [prototipo](prototipo/README.md) su Linux; I3 e I4 funzionano su NOVA OS, in QEMU.**

## 1. Percorso di un evento

```mermaid
flowchart LR
  D[Driver] --> I[Input Manager]
  I --> G[Gesture Manager]
  A[Accessibility Service] --> G
  P[(Profilo)] --> G
  G --> S[Desktop Shell e Window Manager]
  G --> F[Finestra attiva]
```

L'Input Manager trasforma i dati dei driver in contatti con posizione e istante. Il Gesture Manager riconosce i gesti e cerca l'azione nel profilo. La posizione delle finestre serve a decidere a chi appartiene un tocco sullo schermo: la fornisce il Window Manager.

Clic e tasti non passano dal [Gesture Manager](NOVA_GESTURE_MANAGER.md), e le dita arrivano subito anche alla finestra: se il servizio si ferma, mancano solo i gesti del sistema.

## 2. Clic e doppio clic

Il clic singolo seleziona **subito**, senza attendere un eventuale secondo clic. Il secondo, se arriva in tempo e nello stesso punto, apre.

Se l'utente sceglie "un clic apre", il doppio clic sullo stesso elemento non ha un'azione propria. Averle entrambe obbligherebbe il sistema ad aspettare circa mezzo secondo a ogni clic.

Il sistema distingue anche il triplo clic, che all'inizio non ha un'azione. "Pressione multipla" nella REV17 indica questi clic ripetuti.

Il prototipo su Linux oggi apre una cartella al secondo clic a qualunque distanza di tempo: va adeguato.

## 3. Pressione prolungata

I gradi 0,5, 1, 3 e 10 secondi si attraversano in ordine. Se ciascuno scattasse alla propria soglia, per arrivare a Edit Mode si aprirebbero prima anteprima e menu. Perciò:

1. durante la pressione un anello mostra il grado raggiunto e il nome dell'azione;
2. l'azione parte al **rilascio**, per il grado raggiunto;
3. l'ultimo grado configurato parte da solo alla soglia, senza attendere il rilascio;
4. Esc o uno spostamento oltre la soglia annullano;
5. se l'oggetto è trascinabile, lo spostamento avvia il trascinamento.

Nel profilo iniziale i 10 secondi non hanno un'azione, quindi Edit Mode si apre appena si raggiungono i 3 secondi.

A tre secondi l'azione dipende dal componente:

| Componente | Azione |
|---|---|
| Dock, pannelli, widget, launcher, Controlli Rapidi | Edit Mode |
| File, cartelle, elenchi | Selezione multipla |
| Contenuto di un'applicazione | Decide l'applicazione |

## 4. Conflitti

Si applica la prima regola che decide:

1. interazioni riservate al sistema;
2. regole di accessibilità attive;
3. modalità in corso, come Edit Mode o un trascinamento;
4. associazione dell'applicazione attiva;
5. associazione globale del profilo.

Un gesto iniziato non cambia destinatario. Il numero di dita si fissa dopo un breve intervallo, così appoggiarne quattro non produce prima uno swipe a tre. Swipe e pinch si escludono: vince il primo che supera la propria soglia.

Sono riservate Esc, Ctrl+Alt+Canc per la schermata protetta e Ctrl+Alt+Esc per tornare al profilo Standard.

Le Impostazioni rifiutano due azioni per la stessa interazione nello stesso contesto e avvisano quando un'associazione ne nasconde un'altra.

## 5. Azioni

Ogni azione appartiene a un elenco noto e dichiara una categoria:

| Categoria | Esempi | Gesti ammessi |
|---|---|---|
| Libera | Scorrere, cambiare desktop, mostrare un'anteprima | Tutti |
| Reversibile | Chiudere una finestra, spostare nel Cestino | Tutti, con annullamento disponibile |
| Sensibile | Arrestare il computer, terminare la sessione | Tutti, con conferma |
| Distruttiva | Svuotare il Cestino, eliminare definitivamente | Nessun gesto; solo menu o tastiera, con conferma |

Chiudere una finestra è reversibile solo se l'applicazione conserva il lavoro; altrimenti è l'applicazione a chiedere conferma.

## 6. Profili

| Profilo | Differenze rispetto a Standard |
|---|---|
| **Standard** | Valori iniziali della REV17, cap. 4 |
| **macOS-like** | Panoramica con quattro dita verso l'alto, finestre dell'applicazione verso il basso, desktop con quattro dita di lato, scorrimento naturale |
| **Touch** | Un tocco apre, aree attive più grandi, pressione prolungata al posto del clic destro |
| **Minimal** | Solo clic, scorrimento e tastiera; nessun gesto con più dita |
| **Personalizzato** | Copia di Standard modificabile |

Per macOS il riferimento è la [guida Apple ai gesti](https://support.apple.com/102482). In alcune versioni gli stessi gesti usano tre dita.

Il clic sinistro può solo selezionare o aprire: un profilo che lo toglie renderebbe il sistema inutilizzabile e viene rifiutato. Le Impostazioni avvisano se un'azione si raggiunge soltanto con un gesto complesso.

Le scorciatoie iniziali usano il tasto Sistema, così non coprono quelle delle applicazioni. Per esempio Sistema+F e Sistema+Spazio aprono la ricerca, come Ctrl+Alt+R per chi usa NOVA OS in una finestra di Windows, Maiusc+Sistema+Spazio il launcher, Sistema+E apre Edit Mode, Sistema+Tab mostra le finestre, Sistema+B e Sistema+T passano alla barra e al dock, Sistema+I apre le Impostazioni, Sistema+N le notifiche, Sistema+A i Controlli rapidi. Fanno eccezione quelle ormai abituali per le finestre: Alt+Tab, Alt+F4, Alt+F7 e Alt+F8. L'elenco completo è in [`presets.rs`](../../graphics/nova-interaction/src/presets.rs).

Le preferenze sono locali e appartengono all'utente. Il file esportato ha una versione, contiene soltanto associazioni e non include nomi di file o dati personali. Il file è testo semplice, una voce per riga, fino a 64 KiB. Si accetta per intero o si rifiuta, indicando la riga sbagliata:

```text
associa clic:sinistro seleziona
associa in=shell pressione:3 modalità-modifica
associa app=org.nova.files tocco:3 cerca
```

Le associazioni per applicazioni assenti restano inattive e vengono segnalate.

## 7. Edit Mode

- Una griglia guida l'allineamento; i componenti non possono uscire dallo schermo né sovrapporsi in modo da nascondere un comando essenziale.
- "Annulla", "Ripristina" e "Fine" sono sempre visibili. Un layout non confermato torna al precedente dopo un arresto.
- Forma e colori restano nei limiti dei token: contrasto minimo e area attiva di 28×28 non si possono ridurre.
- Da tastiera: Tab sceglie il componente, le frecce lo spostano, Maiusc e frecce lo ridimensionano, Invio conferma, Esc annulla.
- Le schermate fornite dal responsabile del progetto mostrano due soluzioni utili: le impostazioni del pannello accanto all'elemento modificato, con anteprime di posizione, larghezza e opacità; schede dei gesti con disegno del movimento, attivazione, azione e interruttore. Sono riferimenti funzionali: grafica e testi NOVA restano originali.

## 8. Accessibilità

- L'azione al rilascio e la possibilità di annullare seguono il criterio [WCAG 2.5.2](https://www.w3.org/WAI/WCAG22/Understanding/pointer-cancellation).
- Ogni gesto con più dita o con un percorso ha un'alternativa a clic singolo e una da tastiera.
- Le durate si possono moltiplicare o sostituire: una pressione di tre secondi può diventare un comando nel menu.
- Lo screen reader annuncia ingresso e uscita da Edit Mode, il grado raggiunto e l'azione eseguita. I suoi gesti hanno la precedenza.

## 9. Tappe

| Tappa | Risultato | Verifica | Prerequisito |
|---|---|---|---|
| **I1** Regole | Libreria Rust `nova-interaction`, `no_std`: gesti, durate, conflitti, profili, formato di esportazione | Sequenze di eventi registrate, casi limite, file importati non validi | Approvazione |
| **I2** Prototipo | Doppio clic, pressione prolungata, Edit Mode e pagina Impostazioni nel prototipo su Linux | Immagini di confronto, tastiera, albero semantico | I1 |
| **I3** Input reale | Driver di tastiera, mouse e multitouch virtuali, Input Manager | Eventi inviati da QEMU | Fase 12 |
| **I4** Servizio | Gesture Manager isolato, profili salvati | Arresto e riavvio senza perdere clic e tasti; persistenza dopo il riavvio | Fase 13 |
| **I5** Desktop | Impostazioni ed Edit Mode nella Desktop Shell | Criteri della REV17, cap. 11 | I4, tappa G8 |
| **I6** Dispositivi fisici | Touchpad e touchscreen reali | Prove per modello | Hardware e autorizzazione |

I4 è in funzione con il [servizio dei gesti](NOVA_GESTURE_MANAGER.md) e le [scelte di ogni utente](NOVA_INTERACTION_SETTINGS.md). I3 è in funzione con il [servizio grafico](../display/finestre.md) (tappa 12.6) per finestre, scorciatoie e gesti. Di I5 funziona [Edit Mode](NOVA_EDIT_MODE.md) per il dock. I [desktop virtuali](../display/finestre.md#desktop-virtuali) e la [panoramica](../display/finestre.md#panoramica) funzionano con tasti e gesti.

I2 mostra regole reali in un prototipo: le preferenze valgono per la prova in corso e non equivalgono a un servizio di NOVA OS.

Nel prototipo:

- funzionano selezione, apertura delle cartelle, anteprima, menu contestuale, selezione multipla, menu Applicazioni, Controlli rapidi, ricerca, chiusura della finestra ed Edit Mode. Le altre operazioni vengono riconosciute e dichiarate assenti;
- l'indicatore compare dopo 250 ms e solo se una pressione prolungata ha un effetto. Il testo indica che cosa accadrebbe rilasciando;
- in Edit Mode si modificano dock, dock laterale e Controlli rapidi: posizione, larghezza, opacità, arrotondamento, colore e visibilità dei dock. L'opacità non scende sotto quella del tema, perché oltre quel limite il contrasto non è verificato;
- da tastiera Invio apre l'elemento con il focus. Con un componente selezionato in Edit Mode, conferma la disposizione.

Restano per le tappe successive: scelta delle associazioni una per una, schede dei gesti, widget, più schermi, annunci di Edit Mode allo screen reader e salvataggio.

La REV19 aggiunge requisiti non ancora realizzati. La colonna "Tappa" è una proposta; ogni voce richiede un piano e l'approvazione prima di modificare il codice:

| Aggiunta | Situazione in `nova-interaction` | Tappa |
|---|---|---|
| Soglie e velocità per applicazione | Le soglie valgono per l'intero profilo | Prima di I4 |
| Profilo assegnato a un'applicazione o a un contesto | Un solo profilo attivo. I singoli gesti possono cambiare in [una sola applicazione](../decisions/0213-gesti-per-applicazione.md) | Prima di I4 |
| Regole disattivate senza cancellarle | Una regola esiste oppure no | Prima di I4 |
| Profili iniziali modificabili e ripristinabili | Si possono solo duplicare | Prima di I4 |
| Migrazione del formato tra versioni | Il formato ha una versione, senza migrazione | I4 |
| Penne, riscontro sonoro e aptico | Assenti | I5 e I6 |
| Allineamento, margini e dichiarazione dei componenti | Edit Mode regola posizione, larghezza e aspetto | I5 |

## 10. Prestazioni

Obiettivi iniziali, da misurare e correggere: riconoscimento sotto 1 ms per evento, nessuna memoria allocata per evento, nessun ritardo aggiunto a puntatore e tasti. Nelle prove il riconoscimento richiede meno di un microsecondo per evento e non alloca memoria. L'attesa necessaria a distinguere un gesto non blocca il movimento del puntatore.
