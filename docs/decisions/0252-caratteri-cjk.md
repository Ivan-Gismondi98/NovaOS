# 0252 — Caratteri cinesi, giapponesi e coreani

- **Stato:** Piano approvato. Prima, seconda e terza tappa realizzate; resta lo studio della scrittura. Le scelte della seconda e della terza tappa sono da rivedere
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

## Seconda tappa

Scelte prese il 31 dicembre 2026 durante il lavoro delegato, da rivedere.

| Scelta | Motivo |
|---|---|
| L'applicazione usa i caratteri direttamente dalla memoria prestata | Una copia ciascuna occuperebbe da 10 a 50 MB per ogni finestra aperta. Dopo averli letti il gestore rinuncia al diritto di modificarli |
| La forma degli ideogrammi segue le lettere vicine: kana giapponesi, hangul coreani, bopomofo tradizionali; senza, il cinese semplificato e poi il tradizionale | Unicode dà lo stesso codice a forme diverse. Il sistema oggi è solo in italiano, quindi la lingua dell'utente non aiuta: quando si potrà scegliere avrà la precedenza, come previsto dal piano |
| A capo secondo lo standard Unicode, UAX 14, con `unicode-linebreak` 0.1.5 (Apache-2.0), senza dipendenze | Mai una virgola o una parentesi chiusa all'inizio di una riga. La libreria era già tra quelle del progetto |
| In coreano si va a capo tra le parole, e dentro una sola se è più larga della riga | È l'uso comune nei testi coreani |
| Nelle altre lingue l'a capo resta quello di prima | Nessuna finestra già verificata cambia |

I caratteri provati sono Noto Sans CJK 2.004, scaricati dal repository `notofonts/noto-cjk` con un'impronta fissata in `tools/nova-dev/src/writings.rs`. Non sono nel repository di NOVA OS.

## Terza tappa

Scelte prese il 31 dicembre 2026 durante il lavoro delegato, da rivedere.

| Scelta | Motivo |
|---|---|
| Il gestore presta gli stessi caratteri anche alla scrivania, alla finestra che sceglie un file e a RustyTerminal | Appartengono alla sessione dell'utente come le applicazioni, e ricevono la stessa memoria in sola lettura |
| La scrivania li riceve quando si avvia | Dopo un'installazione li mostra dall'accesso successivo, senza chiudere le finestre aperte |
| Nel terminale ogni ideogramma sta al centro di due celle | È la larghezza che i programmi si aspettano: le colonne restano allineate |
| Nel terminale la forma degli ideogrammi si sceglie riga per riga | Un elenco di file mescola spesso lingue diverse |

### Titoli delle finestre

I titoli li disegna il servizio grafico, che è un servizio di sistema. La copia dei caratteri appartiene invece alla sessione: se il servizio la leggesse, dovrebbe fidarsi di una memoria che non può controllare.

| Alternativa | Per | Contro |
|---|---|---|
| **Il titolo lo disegna la scrivania**, che consegna l'immagine al servizio | La scrivania è di sistema e ha già i caratteri | Un passaggio in più a ogni cambio di titolo |
| Il titolo lo disegna l'applicazione, come il contenuto | Nessuna memoria in più, il servizio non legge altri caratteri | Un'applicazione potrebbe mostrare un titolo diverso da quello dichiarato |
| Una copia per il servizio grafico | Il percorso più semplice | Fino a 50 MB riservati all'avvio, anche a chi non li usa |

**Realizzata la prima: scelta fatta al posto di Il Señor durante il lavoro delegato, da rivedere.**

- La scrivania disegna solo i titoli che contengono lettere cinesi, giapponesi o coreane, con l'ingrandimento dello schermo in cui sta la finestra. Gli altri restano al servizio grafico.
- Consegna solo l'opacità di ogni pixel, al massimo 128 KiB: il colore, la posizione e lo spazio li decide il servizio. Un titolo troppo largo svanisce verso la fine.
- Il servizio accetta la richiesta soltanto dalla scrivania, controlla le misure e copia subito l'immagine. La usa solo se il titolo è ancora quello.
- Finché l'immagine non arriva, o se la scrivania si interrompe prima di consegnarla, si vedono i riquadri vuoti di prima. Lo stesso accade nella parte di una finestra che si trova su un secondo schermo con un altro ingrandimento.

## Conseguenze

- La firma definitiva non esiste ancora: fino ad allora i pacchetti si provano con la chiave di sviluppo e non si distribuiscono.
- Senza pacchetto, i testi in queste lingue continuano a mostrare riquadri vuoti.

## Verifica

Schermate in QEMU per le quattro scritture, installazione e rimozione, pacchetti alterati o incompleti, memoria con molte finestre aperte.
