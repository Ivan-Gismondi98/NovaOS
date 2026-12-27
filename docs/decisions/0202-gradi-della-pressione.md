# 0202 — Gradi della pressione prolungata

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** REV17, cap. 4 e 8; decisione [0179](0179-pressione-prolungata.md), che completa

## Contesto

La pressione prolungata su dock e barra aveva un solo grado, mentre la specifica ne prevede più d'uno, mostrato durante la pressione e annullabile con Esc. Come passare da uno all'altro è già in [NOVA Interaction Engine](../design/NOVA_INTERACTION_ENGINE.md), cap. 3.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Quanti gradi | Due, sullo stesso punto. Il secondo inizialmente non fa nulla | Oltre, ricordare che cosa fa ognuno diventa difficile |
| Quando parte | Il primo grado al rilascio, l'ultimo appena raggiunto | È la regola già approvata: il secondo non attiva il primo, e chi ne usa uno solo non deve rilasciare |
| Che cosa si vede | Accanto al punto premuto, `Rilascia: …` e `Continua: …` con il nome delle operazioni | Il testo si capisce senza conoscere i gradi. L'anello previsto per il tempo, presente nel prototipo, manca ancora |
| Tempo del secondo grado | Si aggiunge a quello del primo, da 0,5 a 10 secondi. Inizialmente 3 | I due gradi non possono scambiarsi né coincidere |
| Come si annulla | Si sposta il puntatore, o si preme Esc | Raggiunto un grado, dock o barra prendono la tastiera fino al rilascio, poi la rendono |

## Conseguenze

- Con un solo grado nulla cambia: Edit Mode si apre ancora dopo tre secondi, senza rilasciare.
- Le operazioni possibili sono le stesse per i due gradi: nessuna chiude o elimina qualcosa.
- Mentre l'indicazione è visibile, la finestra in uso non riceve la tastiera.

## Verifica

Su Linux: gradi, tempi, annullamento, file, profili e pagina delle Impostazioni. In QEMU:

- `gesti`: `mario` assegna i due gradi. Rilasciando al primo si apre il launcher, arrivando al secondo l'elenco delle notifiche. Una pressione sulla barra si annulla con Esc;
- `disposizione`: con le scelte iniziali Edit Mode si apre ancora tenendo premuto.
