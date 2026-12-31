# 0344 — Isolamento dei dispositivi su ARM64

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** REV20, Fase 18; [Dispositivi](../kernel/dispositivi.md#isolamento-della-memoria), [decisione 0165](0165-isolamento-amd.md), [decisione 0348](0348-interrupt-dei-dispositivi-su-arm64.md)

## Contesto

Sui computer Intel e AMD ogni dispositivo raggiunge solo la memoria del proprio driver. Su ARM64 la stessa protezione la offre un'unità diversa, SMMUv3. Mancava, quindi i driver dovevano essere fidati.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Codice | **Una terza unità accanto a quelle di Intel e AMD** | Le regole di sicurezza restano in un solo punto |
| Tabelle | **Primo stadio, nello stesso formato dei processori** | È quello che l'unità di QEMU 8.2 offre senza altre impostazioni |
| | Secondo stadio, pensato per le macchine virtuali | Da aggiungere se un computer offrisse solo questo |
| Interrupt | **Ogni dispositivo raggiunge anche la pagina in cui si inviano** | Per SMMUv3 un interrupt è una scrittura come le altre. Il controller accetta solo quelli assegnati a chi scrive |
| Dispositivi che nessuno usa | **Un dominio comune con la sola pagina degli interrupt** | A differenza di una voce che vieta tutto, gli accessi rifiutati vengono segnalati |
| Dispositivi non previsti | **Nessuna voce** | Per SMMUv3 una voce assente rifiuta ogni accesso |
| Unità incomplete, precedenti o con difetti noti | **Isolamento non attivato** | Un'attivazione parziale darebbe una falsa sicurezza |

## Decisione

Come descritto in [Dispositivi](../kernel/dispositivi.md#isolamento-della-memoria). Se anche un solo dispositivo non passa da un'unità utilizzabile, l'isolamento resta spento e il kernel lo scrive.

## Conseguenze

- Un dispositivo che non si può ripristinare, come una scheda audio HDA, passa al driver successivo anche su ARM64.
- Se il firmware riserva aree di memoria a un dispositivo (nodi RMR della tabella IORT), l'isolamento resta spento: vanno gestite prima di provare un computer reale che ne abbia.
- QEMU non simula la cache dell'unità con i suoi casi limite: l'ordine delle modifiche segue la specifica, ma nessun computer ARM64 è stato provato.

## Verifica

Test di `nova-iommu` e `nova-acpi`; scenari `arm64-iommu` e `arm64-audio-hda`, e tutti gli altri con driver, che ora usano l'unità. `arm64-dispositivi` controlla il funzionamento senza.
