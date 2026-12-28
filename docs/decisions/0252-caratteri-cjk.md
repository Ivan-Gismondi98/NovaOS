# 0252 — Caratteri cinesi, giapponesi e coreani

- **Stato:** Piano approvato. Prima tappa realizzata; le altre si realizzano una alla volta
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor, il 28 dicembre 2026, prima per l'installazione a parte e poi per il piano, «parti dalla prima tappa»
- **Riferimenti:** decisioni [0060](0060-formato-dei-pacchetti.md), [0241](0241-applicazioni-da-un-file.md), [0246](0246-greco-e-cirillico.md) e [0250](0250-ebraico-e-arabo.md)

## Contesto

I caratteri dell'interfaccia sono copiati dentro ogni programma: insieme pesano meno di mezzo MB. Quelli per cinese, giapponese e coreano sono molto più grandi.

| Noto Sans, licenza OFL 1.1 | Dimensione |
|---|---|
| Cinese semplificato | 17,8 MB |
| Cinese tradizionale | 11,9 MB |
| Coreano | 10,4 MB |
| Giapponese | 9,6 MB |

## Alternative

| Alternativa | Per | Contro |
|---|---|---|
| **Installati a parte** | Il sistema non cresce per chi non li usa | Serve un passaggio in più a chi li usa |
| Nel sistema | Funzionano subito | 50 MB per tutti |
| Dentro ogni programma, come oggi | Nessun servizio nuovo | Ogni programma crescerebbe di 50 MB |

## Raccomandazione

1. **Pacchetti di caratteri**, un tipo nuovo senza programmi. Li installa un amministratore, per tutti. Un servizio li legge una volta e li presta in sola lettura alle applicazioni.
2. **Testo nelle finestre**, con a capo corretto e precedenza alla lingua dell'utente.
3. **Impostazioni e RustyTerminal**, con gli ideogrammi su due colonne.
4. **Studio della scrittura**: comporre le parole dalla tastiera richiede librerie e dizionari, da scegliere con un piano a parte.

I pacchetti di caratteri portano solo la firma del progetto: ogni applicazione legge questi file, e uno alterato le toccherebbe tutte.

## Prima tappa

| Scelta | Motivo |
|---|---|
| Un manifesto con `tipo = caratteri`, e solo caratteri e licenza | Nulla da eseguire, e un controllo semplice da verificare |
| Solo la firma che il sistema porta con sé per gli aggiornamenti | È già presente su ogni computer e cambia con il sistema |
| Installazione dalla pagina delle Impostazioni che già installa da un file | RustyStore cerca solo negli archivi: un secondo modo di scegliere un file sarebbe un doppione |
| Li legge il servizio dei pacchetti, che ricontrolla firma e impronta | È l'unico che scrive in quella cartella. Un servizio in più riserverebbe altra memoria |
| La copia condivisa appartiene alla sessione | I servizi riservano all'avvio la memoria che dichiarano: 50 MB occupati anche senza caratteri installati |
| Le applicazioni la ricevono all'avvio, in sola lettura | Nessun canale in più: il gestore ha quasi esaurito quelli che può attendere insieme |

In QEMU quattro applicazioni in più, con caratteri di 12 MB, occupano insieme circa 7 MiB invece dei 48 che servirebbero con una copia ciascuna. La prova usa dati al posto di caratteri veri, che nessuno interpreta: le schermate arrivano con la seconda tappa.

## Conseguenze

- La firma definitiva non esiste ancora: fino ad allora i pacchetti si provano con la chiave di sviluppo e non si distribuiscono.
- Senza pacchetto, i testi in queste lingue continuano a mostrare riquadri vuoti.

## Verifica

Schermate in QEMU per le quattro scritture, installazione e rimozione, pacchetti alterati o incompleti, memoria con molte finestre aperte.
