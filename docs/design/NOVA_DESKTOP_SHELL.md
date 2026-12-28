# NOVA Desktop Shell

**Stato: direzione approvata, mockup statici in [`mockups/`](mockups/README.md).** Barra, dock e launcher esistono dalle tappe 13.3 e 13.4, vedere [Scrivania](../apps/scrivania.md); il resto no.

## 1. Struttura

| Area | Contenuto | Posizione |
|---|---|---|
| Barra | Logo, menu, stato, orologio, profilo | In alto, 40 px. L'utente può metterla [in basso](../decisions/0208-posizione-della-barra.md) |
| Desktop | Icone, menu contestuale, selezione, widget facoltativi | Area libera |
| Dock | Applicazioni e preferite, applicazioni aperte e finestre ridotte a icona, cestino | Inferiore o laterale, mai entrambi |
| Selettore dei desktop | Panoramica e numeri | In basso a sinistra |
| Launcher | Ricerca, categorie, preferite, recenti, arresto | Pannello da 488×424 |
| Controlli Rapidi | Interruttori e cursori | In alto a destra |
| Notifiche | Avvisi e cronologia | In basso a destra |

Ordine dei livelli, dal basso: sfondo, icone, widget, finestre, dock e barra, pannelli, notifiche, dialoghi di autorizzazione. Questi ultimi appartengono al sistema e un'applicazione non può coprirli né imitarli.

## 2. Differenze fra i riferimenti

"Stessa gerarchia dei menu" è un requisito, ma le immagini divergono. Proposte:

| Tema | Pure | Cosmic | Deep Blue | Proposta |
|---|---|---|---|---|
| Menu | Applicazioni, Finestre, Aiuto | Applicazioni, File, Vista, Aiuto | Applicazioni, Finestre, Impostazioni, Aiuto | Applicazioni, Finestre, Aiuto, come nella richiesta |
| Dock laterale | No | Sì, insieme a quello inferiore | No | Uno solo, inferiore o laterale, in ogni tema |
| Controlli Rapidi | 6 | 4 | 6 | 6, configurabili |
| Percentuali dei cursori | No | Sì | Sì | Sì |
| Anteprima nel File Manager | No | Sì | No | Pannello attivabile |
| Barra di navigazione | Home | Su | Su e aggiorna | Indietro, avanti, su, aggiorna |
| Orologio | Ora sopra la data | Ora sopra la data | Su una riga | Ora sopra la data |
| Desktop virtuali | 3 | Non visibili | 4 | Numero variabile |

La richiesta attribuisce un dock laterale anche a Deep Blue: nell'immagine c'è solo il menu laterale del launcher. La disposizione laterale è comunque prevista.

Altre correzioni:

- Unità `C:` e `D:` sono una convenzione di Windows: si mostrano i nomi dei volumi. Il formato dei percorsi dipende dal VFS, ancora da definire.
- "Airplane Mode" diventa "Modalità aereo".
- In Pure la barra laterale del File Manager sporge sotto la finestra: è un difetto dell'immagine.
- "Sistema protetto" compare solo se un servizio di sicurezza reale fornisce lo stato.

## 3. Servizi necessari

Le fasi sono quelle del Documento operativo.

| Funzione | Servizio | Fase |
|---|---|---|
| Finestre, focus, desktop virtuali | Compositor e Window Manager | 12 |
| Barra, dock, launcher | Toolkit e Shell | 13 |
| Avvio delle applicazioni | Application Manager | 14, ma serve alla 13 |
| File e cestino | NOVA Storage, VFS, permessi | 8 e 9 |
| Wi-Fi, Bluetooth, VPN, modalità aereo | Rete | 10 |
| Volume e microfono | Audio | 11 |
| Aggiornamenti e rollback | NOVA Update | 14 |
| NOVA Vault | Vault | 16 |
| Batteria, luminosità, temperatura | Power Manager | **Non assegnata** |
| Profili di prestazioni | Performance Engine | **Non assegnata** |

Tre punti vanno chiariti in una nuova revisione: la Fase 13 richiede un avvio minimo delle applicazioni previsto solo nella 14; Power Manager e Performance Engine non compaiono nelle Fasi 0-19.

Finché un servizio manca, la sua voce non compare oppure è "Non disponibile" con la motivazione. Non si usano valori di prova fuori dai test.

## 4. Affidabilità

- La Shell è un processo separato dal compositor: se si arresta, le finestre restano aperte e il gestore delle applicazioni la riavvia.
- L'avvio di un'applicazione è asincrono e non blocca la Shell.
- Dopo arresti ripetuti parte una sessione essenziale: tema solido, nessuna animazione, terminale e impostazioni.
- Un'applicazione bloccata si può sempre spostare e chiudere.
- La schermata di blocco nasconde il contenuto delle notifiche per impostazione predefinita.

## 5. Tastiera

Ogni funzione è raggiungibile senza mouse: launcher, passaggio fra finestre, affiancamento, cambio di desktop, Controlli Rapidi, notifiche. Le combinazioni si definiscono con i prototipi e l'utente può cambiarle: vedere [NOVA Interaction Engine](NOVA_INTERACTION_ENGINE.md).
