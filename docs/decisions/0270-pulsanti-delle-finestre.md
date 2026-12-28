# 0270 — I pulsanti delle finestre sono sfere di vetro

- **Stato:** Approvata; i dettagli sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor ha chiesto pulsanti ispirati a macOS ma più innovativi e, tra sette proposte, ha scelto «Sfere di vetro» il 28 dicembre 2026. I dettagli qui sotto sono di chi li ha realizzati
- **Riferimenti:** [finestre ridotte a icona](0173-finestre-ridotte-a-icona.md), [finestre](../display/finestre.md), [Design System](../design/NOVA_DESIGN_SYSTEM.md#pulsanti-delle-finestre)

## Contesto

I tre pulsanti del titolo erano simboli sottili dello stesso colore, a destra. Si chiede che ricordino un semaforo, come in macOS, senza copiarlo.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Aspetto | Tre sfere di vetro da 16 punti: rossa, ambra e verde, con riflesso, bordo e alone propri | Si riconoscono a colpo d'occhio. Forma, riflessi, colori e simboli sono disegnati per NOVA OS |
| Posizione | A sinistra del titolo. Nelle Impostazioni, pagina Scrivania, si spostano a destra | Chi viene da Windows ritrova il lato abituale |
| Ordine | Sempre chiudi, riduci a icona, ingrandisci, su entrambi i lati | Cambiando lato non si impara un ordine nuovo |
| Zona da premere | 28 × 38 punti ciascuno, senza spazi morti. Il margine appartiene al pulsante più vicino | Rispetta il minimo per il mouse. Con le dita il Design System chiede 40 punti, che erano la larghezza di prima: è un limite aperto |
| Puntatore sopra | La sfera indicata cresce a 19 punti e tutte mostrano il simbolo | Si legge la funzione prima di premere |
| Pressione | La sfera si scurisce. Si agisce al rilascio, solo se il puntatore è ancora lì | Un errore si annulla spostandosi |
| Simboli sempre visibili | Con contrasto aumentato, con il lettore dello schermo e dopo un tocco | Il significato non può dipendere solo dal colore, e un dito non passa sopra senza premere |
| Finestre non in uso | Sfere spente, con il solo contorno. Si accendono passandoci sopra | Resta evidente quale finestra è in uso |
| Finestra ingrandita | Le frecce del pulsante verde si girano verso l'interno | Dice che la finestra tornerà com'era |
| Lettore dello schermo | Dice «Chiudi», «Riduci a icona», «Ingrandisci» o «Ripristina» quando si raggiunge un pulsante | Con mouse e dita il nome non si poteva sapere |
| Passaggio da uno stato all'altro | Immediato | Nessun costo e nessuna differenza per chi riduce le animazioni |
| Che cosa si ridisegna | Solo la zona dei pulsanti | Muovere il puntatore non deve ridisegnare la finestra |

Le scorciatoie restano le stesse: Alt+F4 chiude, Sistema+Su ingrandisce, Sistema+Giù riduce a icona.

## Contrasto

Una prova automatica controlla che, nei tre temi e anche con il contrasto aumentato, ogni sfera si distingua dalla barra e ogni simbolo dalla propria sfera con un contrasto di almeno 3:1, come chiede il criterio WCAG 1.4.11.

## Alternative

- **Simboli di NOVA in tre varianti sobrie.** Scartate da Il Señor.
- **Semaforo, anelli al neon, linea di luce.** Proposte insieme alle sfere, non scelte.
- **Ordine invertito a destra, con Chiudi nell'angolo.** Più vicino a Windows, ma l'ordine cambierebbe con il lato. Si può rivedere.

- **Sfere distanti 40 punti.** Più comode con le dita, ma meno raccolte dell'immagine scelta. Si può rivedere dopo una prova su uno schermo tattile vero.

## Conseguenze

- `Style` di `nova-window-manager` ha `button_margin` e `has_buttons_on_right`; `title_buttons` dice al disegno che cosa mostrare.
- `nova-ui-core` ha `Paint::Vertical`, una sfumatura verticale tra due colori.
- I colori sono in `docs/design/design-system/base.tokens.json`, gruppo `window-button`, uguali in ogni tema.
- La preferenza è `pulsanti-finestre`, per ogni utente.
- Le schermate della documentazione precedenti a questa decisione mostrano ancora i pulsanti di prima.

Il riquadro sul pulsante verde per scegliere tutto lo schermo o una metà è una proposta a parte, **non ancora approvata**.

## Verifica

Su Linux: posizione su entrambi i lati, risposta a puntatore e dita, rilascio altrove, nomi per il lettore, contrasto nei tre temi, zona ridisegnata uguale a un disegno completo. In QEMU lo scenario `desktop` confronta ogni punto dello schermo con un pulsante indicato, premuto e lasciato altrove, a sinistra e a destra; `lettore` controlla il nome pronunciato. **Su un computer fisico non sono ancora stati provati.**
