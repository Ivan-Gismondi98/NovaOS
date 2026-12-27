# Fase 13: verifica dei criteri

Stato al 27 dicembre 2026. **La fase non è conclusa:** mancano la voce del lettore dello schermo e l'esame di una persona. La chiusura spetta al responsabile del progetto.

I requisiti sono quelli della Fase 13 della specifica, del piano approvato il 26 dicembre 2026 e delle cinque precisazioni con cui è stato approvato. Tutto è provato in QEMU, niente su un computer fisico.

## Requisiti della specifica

| Requisito | Stato | Dove si verifica |
|---|---|---|
| Componenti dell'interfaccia in Rust, testo e disegno | Raggiunto | Scenario `componenti`; [componenti](../design/componenti.md) |
| Finestre, composizione e input | Raggiunto | [Fase 12](../display/verifica-fase-12.md); scenari `desktop`, `gesti` e `interazione` |
| Temi chiari e scuri, personalizzazione | Raggiunto | Scenari `preferenze` e `impostazioni` |
| Barra, dock, launcher | Raggiunto | Scenari `scrivania`, `launcher` e `disposizione` |
| Notifiche | Raggiunto | Scenario `notifiche` |
| Controlli rapidi | In parte: rete in sola lettura, volume e Non disturbare. Luminosità, Bluetooth e batteria richiedono driver | Scenario `controlli` |
| Desktop virtuali, panoramica, finestre affiancate | Raggiunto | Scenario `desktop` |
| Impostazioni | In parte: mancano schermi, energia e dispositivi audio | Scenari `impostazioni`, `impostazioni-suoni`, `impostazioni-rete` e `gesti` |
| Permessi chiesti all'utente | Raggiunto | Scenario `primo-avvio` |
| Gestore dei file | Sì | Scenario `rustyfiles` |
| Uso di processore e memoria | Raggiunto | Scenari `monitor` e `servizi` |
| Lettore dello schermo | In parte: frasi complete, manca la voce | Scenario `lettore` |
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
- Il lettore dello schermo usato da chi ne ha davvero bisogno, quando avrà una voce.

## Tempi

I [tempi delle finestre](../display/verifica-fase-12.md#tempi) su un computer reale sono precedenti alla Fase 13. Senza KVM i tempi dipendono dall'emulatore e non descrivono il sistema: la misura va ripetuta con `cargo nova run --scenario tempi-finestre --kvm`.

## Che cosa resta prima della chiusura

1. La scelta della libreria per la voce, che riguarda la licenza di ciò che si distribuisce.
2. L'esame visivo e dell'uso, con [`cargo nova desktop`](../development/build-e-test.md#usare-nova-os).
3. La misura dei tempi con KVM, ora che finestre e menu compaiono e si chiudono con un'animazione.
