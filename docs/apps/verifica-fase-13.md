# Fase 13: verifica dei criteri

Stato al 27 dicembre 2026. **La fase non è conclusa.** La chiusura spetta al responsabile del progetto.

I requisiti sono quelli della Fase 13 della specifica, del piano approvato il 26 dicembre 2026 e delle cinque precisazioni con cui è stato approvato. Tutto è provato in QEMU, niente direttamente su un computer fisico.

## Requisiti della specifica

| Requisito | Stato | Dove si verifica |
|---|---|---|
| Componenti dell'interfaccia in Rust, testo e disegno | Raggiunto | Scenario `componenti`; [componenti](../design/componenti.md) |
| Finestre, composizione e input | Raggiunto | [Fase 12](../display/verifica-fase-12.md); scenari `desktop`, `gesti` e `interazione` |
| Temi chiari e scuri, personalizzazione | Raggiunto | Scenari `preferenze` e `impostazioni` |
| Barra, dock, launcher | Raggiunto | Scenari `scrivania`, `launcher` e `disposizione` |
| Notifiche | Raggiunto | Scenario `notifiche` |
| Controlli rapidi | In parte: rete in sola lettura, volume e Non disturbare. Luminosità, Bluetooth e batteria richiedono driver | Scenario `controlli` |
| Desktop virtuali, panoramica, finestre affiancate o ridotte a icona | Raggiunto | Scenario `desktop` |
| Impostazioni | In parte: mancano i dispositivi audio | Scenari `impostazioni`, `impostazioni-suoni`, `impostazioni-rete`, `gesti` e `ingrandimento` |
| Permessi chiesti all'utente | Raggiunto | Scenario `primo-avvio` |
| Gestore dei file | Sì | Scenario `rustyfiles` |
| Uso di processore e memoria | Raggiunto | Scenari `monitor` e `servizi` |
| Lettore dello schermo | Frasi complete, con una voce italiana | Scenari `lettore` e `voce` |
| Uso con la sola tastiera | Raggiunto | Parti degli scenari `scrivania`, `launcher`, `disposizione`, `gesti` e `accesso`; `scorciatoie` per cambiarle |
| Contrasto e testo ingrandito | Raggiunto | Controllo automatico dei colori di ogni tema; testo al 200% su Linux in scrivania, Impostazioni e RustyFiles |
| Animazioni, anche ridotte o spente | Raggiunto | Prove su Linux per i passaggi intermedi, scenari in QEMU per l'immagine finale; decisioni [0137](../decisions/0137-animazioni.md) e [0155](../decisions/0155-animazioni-di-chiusura.md) |

## Precisazioni del responsabile del progetto

| Precisazione | Stato | Dove si verifica |
|---|---|---|
| Una copia interrotta lascia intatto l'originale e non appare completa; tra dischi diversi si copia, si verifica e solo dopo si elimina | Raggiunto. Lo spostamento su una chiavetta è provato in QEMU; le interruzioni a ogni passo, su Linux | [RustyFiles](rustyfiles.md) |
| Il blocco dello schermo è un componente fidato e separato, e prima dello sblocco nulla della sessione è accessibile | Raggiunto, anche durante un guasto | Scenari `accesso` e `inattivita`; [decisione 0134](../decisions/0134-accesso-e-blocco.md) |
| Se la scrivania si arresta, le finestre continuano e la scrivania riparte | Raggiunto, cinque guasti di seguito | Scenario `scrivania` |
| Il lettore dello schermo è previsto dall'inizio | Raggiunto: ogni componente comunica ruolo, nome e stato dalla tappa 13.1 | [Decisione 0135](../decisions/0135-lettore-dello-schermo.md) |
| Le prove con il tocco distinguono QEMU da uno schermo tattile | Sotto, [Che cosa richiede un computer fisico](#che-cosa-richiede-un-computer-fisico) | |

## Che cosa richiede un computer fisico

- Quanto siano comodi gesti, tocco prolungato e trascinamento con dita vere.
- La fluidità su un monitor vero, con e senza trasparenza.
- Luminosità, batteria, Bluetooth e sospensione.
- Il lettore dello schermo usato da chi ne ha davvero bisogno.

## Tempi

I [tempi delle finestre](../display/verifica-fase-12.md#tempi) sono stati ripetuti il 27 dicembre 2026 su un computer reale, con KVM. In media ogni azione sta nei 16,7 ms di uno schermo a 60 Hz. Resta da spiegare un massimo di 25-29 ms mentre si trascina una finestra in 4K.

## Prova sul computer del responsabile del progetto

Il 27 dicembre 2026 il responsabile del progetto ha usato la scrivania per circa due ore con `cargo nova desktop`, in QEMU con KVM: nessun errore, riavvio e spegnimento riusciti, prova giudicata un successo. La versione era 6be5003, precedente alla voce italiana.

## Che cosa resta prima della chiusura

1. L'ascolto della voce italiana da parte di una persona.
2. La decisione su ciò che manca ancora: vedi [Requisiti della specifica](#requisiti-della-specifica) e le voci «da fare» della Fase 13 in [avanzamento](../avanzamento.md).
