# 0109 — Riconoscimento dei gesti in un servizio

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13
- **Riferimenti:** specifica, REV17, cap. 2, 8 e 11; REV19, cap. 3; decisioni [0026](0026-servizi-con-dipendenze.md) e [0075](0075-input-delle-finestre.md)

## Contesto

La REV17 chiede un NOVA Gesture Manager separato, che si possa riavviare senza fermare puntatore, tastiera e applicazioni. Finora il riconoscimento era una parte del servizio grafico: un suo errore avrebbe chiuso tutte le finestre.

## Decisione

`nova-gesture-manager` è un servizio del sistema. Riceve dal servizio grafico i movimenti delle dita e per ognuno risponde se il gesto appartiene al sistema e, quando finisce, quale operazione chiede.

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa riceve | Numero, fase e posizione delle dita, con l'istante | Non conosce finestre, tasti, testo o applicazioni |
| Risorse | Nessun dispositivo e nessuna cartella | Un suo difetto non dà accesso ad altro |
| Chi può usarlo | Solo il servizio grafico | Il nome è garantito dal gestore dei servizi |
| Le dita intanto | Arrivano subito alla finestra; se il gesto è del sistema, ricevono l'annullamento | Un servizio lento non ritarda il tocco |
| Servizio fermo | Tutte le dita restano alla finestra; il servizio grafico lo cerca di nuovo dopo 100 ms | Clic, tasti e tocchi continuano |
| Servizio che non legge | Il collegamento si chiude, senza attendere | Il puntatore non si deve fermare |
| Scorciatoie, clic e rotellina | Restano nel servizio grafico | Devono funzionare anche senza il servizio, e un tasto non esce da chi deve riceverlo |
| Messaggi | 1024 byte, fino a 64 dita cambiate insieme | Nessuna memoria condivisa da controllare |

## Alternative scartate

- **Tutto l'input attraverso il servizio.** Tasti e password passerebbero da un programma in più, e un guasto fermerebbe la tastiera.
- **Trattenere le dita finché il servizio risponde.** Ogni tocco avrebbe un ritardo.
- **Lasciare il riconoscimento nel servizio grafico.** Più semplice, ma contrario alla REV17.

## Conseguenze

- Un gesto in corso durante un guasto si perde. Quello successivo funziona.
- Il profilo è ancora quello Standard: la scelta e il salvataggio per utente arrivano con la seconda parte della tappa.
- Desktop virtuali e panoramica vengono riconosciuti, ma avranno effetto dalla tappa 13.9.
