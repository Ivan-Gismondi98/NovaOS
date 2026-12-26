# 0050 — Finestre e protocollo del servizio grafico

- **Stato:** Scelte principali approvate; dettagli proposti, da approvare con la pull request
- **Data:** 26 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 12: disegno sul processore, un solo servizio grafico, protocollo NOVA, barra del titolo disegnata dal sistema
- **Riferimenti:** specifica, cap. 17; Fase 12; REV17; decisioni [0010](0010-handle-e-messaggi.md) e [0016](0016-memoria-condivisa.md)

## Contesto

I programmi devono mostrare finestre senza vedere quelle degli altri, e un programma difettoso non deve fermare lo schermo. Driver e kernel per la grafica non sono ancora pronti, ma le regole non ne dipendono e si possono provare prima.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Wayland | Molti programmi esistenti lo usano | Più grande e pensato per altri sistemi; servirà come adattatore per le applicazioni Linux |
| Il programma disegna in un'area dello schermo | Nessuna copia | Vedrebbe o coprirebbe le altre finestre |
| **Protocollo NOVA con immagini in memoria condivisa** | Piccolo, usa handle e permessi già presenti | I programmi esistenti richiedono un adattatore |

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Collegamento | Un canale per programma, senza risposte alle richieste | Meno oggetti del kernel e nessuna attesa reciproca |
| Immagini | Una memoria per finestra, creata dal programma, con due immagini | Le pagine contano nel limite del programma; mentre una è visibile si disegna l'altra |
| Dimensioni | Le decide il servizio, una configurazione alla volta | Un programma lento non riceve una coda di dimensioni già superate |
| Durante il ridimensionamento | Resta visibile l'ultima immagine, fermo il lato opposto a quello trascinato | La finestra non lampeggia e non oscilla |
| Colori | 8 bit per rosso, verde, blu e opacità, già moltiplicata | È il formato del renderer: nessuna conversione |
| Posizione | Non viene comunicata al programma | Non gli serve e rivelerebbe la disposizione dello schermo |
| Focus | Una nuova finestra lo ottiene solo se il programma è già in uso, è appena stato avviato o nessuno lo ha | Chi scrive una password non deve ritrovarsi in un'altra finestra |
| Titoli | Senza caratteri di controllo e di verso della scrittura | Un titolo non deve apparire diverso da com'è |
| Programma che non legge | Perde l'input in eccesso; quando recupera, tasti, pulsanti e dita risultano rilasciati | La memoria resta limitata e nessun tasto rimane premuto |
| Programma che non risponde | Dopo 5 secondi una seconda richiesta di chiusura lo scollega | L'utente può sempre chiudere una finestra, ma mai per errore al primo clic |
| Messaggio errato | Il programma perde canale e finestre | Riparte da uno stato noto, come negli altri servizi |

## Conseguenze

- Il servizio serve al massimo 16 programmi e 64 finestre: per tenerne aperte le memorie i limiti del kernel, oggi 64 oggetti e 4 MiB per memoria, devono crescere.
- Un'immagine non cambia mentre viene letta solo se il programma rispetta il protocollo. Se non lo fa rovina la propria finestra, non le altre.
- Cattura dello schermo e appunti non fanno parte di questa versione: si aggiungono con i permessi della tappa 12.7.

## Verifica

Test di `nova-display-protocol` e `nova-window-manager`. Uso e limiti sono in [Finestre](../display/finestre.md).
