# 0178 — Profili di interazione salvati

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** REV17, cap. 7; decisioni [0130](0130-gesti-scelti-dall-utente.md) e [0176](0176-rustyshot.md)

## Contesto

La specifica chiede di creare, rinominare, duplicare, esportare, importare e cancellare profili propri. Un file importato va controllato per intero e mostrato con le differenze.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove sta un profilo | Un file di testo in `Documenti/Profili`, con il nome del profilo | Esportare e importare diventano una copia. Rinominare, duplicare ed eliminare si fanno con RustyFiles, che ha già il Cestino |
| Che cosa contiene | Profilo di partenza, scorrimento, doppio clic, gesti, clic sul titolo e scorciatoie, come nelle preferenze | È il modo di lavorare, utile anche su un altro computer |
| Che cosa non contiene | Durata delle pressioni, movimento tollerato, gesti semplici | Dipendono dalla persona. Il profilo di un altro non deve toglierle |
| Prima di usarlo | Elenco di ciò che cambia, con il valore di adesso | Può venire da altri |
| File non valido | Rifiutato per intero, con il numero della riga | Nessuna scelta applicata a metà |
| Dopo averlo usato | Le scelte sono copiate nelle preferenze | Eliminare il file non cambia nulla, e non serve sapere quale è attivo |
| Che cosa vedono le Impostazioni | Solo quella cartella | Gli altri documenti non servono |

## Alternative

- **Profili nel servizio delle preferenze, con comandi per esportarli.** Servirebbero messaggi, limiti e pulsanti per operazioni che RustyFiles offre già.
- **Copia attraverso gli appunti.** Senza un file non si porta nulla su un altro computer.
- **Formato `associa` della libreria `nova-interaction`.** Descrive anche regole per applicazione e per contesto, che le Impostazioni non offrono ancora. Quando arriveranno, il numero di versione permetterà di passarvi.

## Conseguenze

- La cartella `Profili` compare nei documenti alla prima apertura delle Impostazioni.
- Un profilo arriva a 1000 byte, come le preferenze, e l'elenco a 50 voci.
- Un nome già usato non si sovrascrive: prima si elimina o si rinomina il file.

## Verifica

Su Linux: scelte personali conservate, righe errate, file troppo lunghi o senza testo, scrittura interrotta, pagina delle Impostazioni. In QEMU, scenario `gesti`: `mario` salva un profilo, ne prova un altro e torna al proprio dopo aver visto le differenze; `anna` non lo trova; il file riletto dal disco è quello atteso.
