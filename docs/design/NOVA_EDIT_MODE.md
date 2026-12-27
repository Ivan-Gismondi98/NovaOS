# NOVA Edit Mode

Modifica della scrivania direttamente sullo schermo. I requisiti sono nella REV17, cap. 5, e nella REV19, cap. 3.3; le scelte nella [decisione 0131](../decisions/0131-edit-mode.md).

![Edit Mode di NOVA OS: dock spostato a sinistra in NOVA Pure e ingrandito in NOVA Deep Blue, con il pannello delle modifiche](prototipo/nova-os-disposizione.jpg)

*Schermate reali in QEMU, affiancate.*

## Uso

| Azione | Mouse | Tocco | Tastiera |
|---|---|---|---|
| Aprire | Pulsante destro sul dock | Tre secondi sul dock | Sistema+E |
| Modificare | Pulsanti e cursore del pannello | Gli stessi | Tab, frecce e Invio |
| Riordinare | Trascinare un'applicazione nel dock, o i pulsanti del pannello | Come con il mouse | Pulsanti del pannello |
| Annullare l'ultima modifica | "Annulla modifica" | "Annulla modifica" | "Annulla modifica" |
| Tornare ai valori del tema | "Ripristina" | "Ripristina" | "Ripristina" |
| Salvare | "Fine" | "Fine" | "Fine" |
| Uscire senza salvare | Pulsante di chiusura | Pulsante di chiusura | Esc |

Mentre si trascina, le altre applicazioni fanno posto subito. Tutto il trascinamento è una sola modifica da annullare, e se si interrompe il dock torna com'era. Il launcher resta al primo posto.

Si apre anche dal menu dell'utente. "Ripristina" riguarda posizione e dimensione: l'ordine delle applicazioni resta.

## Componente modificabile

| Voce | Dock |
|---|---|
| Identificatore | `dock` |
| Posizione | In basso, a sinistra, o quella del tema |
| Dimensione | Dall'80% al 140%, a passi del 10%. All'80% un'icona misura 32 punti, più dell'area minima di 28 |
| Ordine | Applicazioni preferite, che si possono anche togliere |
| Dipendenze | Margini delle finestre ingrandite |
| Permessi | Solo la scrivania dell'utente |

I componenti di un'altra applicazione non si possono modificare: il servizio grafico non offre alcun modo per farlo.

## Prove

Su Linux: anteprima, annullamento, uscita senza salvare, conferma, pressione interrotta o con un movimento, trascinamento con mouse e dito in basso e di lato, profilo senza pressioni prolungate.

In QEMU, scenario `disposizione`:

- `mario` apre con il pulsante destro, sposta il dock, annulla ed esce senza salvare; poi apre con una pressione del dito, rimpicciolisce il dock, trascina un'applicazione al posto di un'altra e conferma;
- `anna`, con la sola tastiera e il testo al 150%, sposta il dock di lato e lo ingrandisce;
- dopo lo spegnimento, sul disco ci sono soltanto le modifiche confermate.

La comodità della pressione con dita vere richiede **uno schermo tattile fisico**.

## Limiti attuali

- Il dock non si trascina da un lato all'altro: si usano i pulsanti.
- Durante la pressione non compare ancora un indicatore.
- Barra, launcher e Controlli rapidi non si possono modificare.
