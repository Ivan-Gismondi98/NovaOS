# 0074 — Applicazioni per Linux nei pacchetti

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** REV16, cap. 4 (Fase 14B); decisioni [0060](0060-formato-dei-pacchetti.md), [0063](0063-gestore-delle-applicazioni.md), [0067](0067-programmi-linux.md) e [0070](0070-librerie-e-memoria-dei-programmi-linux.md)

## Contesto

Un programma per Linux deve potersi installare, avviare e fermare come ogni altra applicazione, con gli stessi permessi. Si aspetta però cartelle con nomi precisi e porta con sé le proprie librerie.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Come si riconosce | **`ambiente = linux` nel manifesto firmato** | L'utente può saperlo prima di installare, e chi pubblica se ne assume la responsabilità |
| | Dedurlo dal programma | Un file alterato o insolito cambierebbe le regole con cui viene avviato |
| Librerie | **Nel pacchetto, nella cartella `radice`** | Ogni applicazione ha quelle con cui è stata provata. NOVA OS non deve distribuire librerie altrui |
| | Un insieme comune fornito dal sistema | Occupa meno disco, ma richiede di scegliere una distribuzione, rispettarne le licenze e seguirne gli aggiornamenti. Si può aggiungere dopo con `richiede` |
| Traduttore | **Un programma del sistema, facoltativo** | Riceve le correzioni con il sistema. Un'edizione può farne a meno: l'applicazione resta installata e l'avvio è rifiutato con un motivo preciso |
| | Una copia in ogni pacchetto | Un difetto resterebbe nelle applicazioni non aggiornate |
| Permessi | **Solo cartelle e rete, come per le altre applicazioni** | Un programma per Linux non può usare segreti e audio di NOVA OS, quindi non ne riceve i canali |
| Memoria dei processi avviati | **In comune con chi li avvia** | `fork` e le shell avviano molti processi, e nessuno sa in anticipo quanta memoria serva a ciascuno |
| | Una parte fissa per processo, sottratta all'avvio | Pochi processi annidati la esaurivano, anche senza usarla |

## Conseguenze

- Un'applicazione per Linux ha 64 MiB in tutto, comunque li divida tra i propri processi. Dalla decisione [0231](0231-finestre-dei-programmi-linux.md) sono 128.
- Il kernel offre l'opzione `SHARE_PAGES`: ogni pagina usata conta anche per chi ha avviato il processo. Il limite complessivo non cambia.
- Chi prepara un pacchetto deve verificare le licenze delle librerie che vi copia. Il repository non ne contiene: le prove le prendono dal computer su cui si eseguono.
- `radice` non può contenere le cartelle che il sistema già offre all'applicazione, per esempio `dati` e `applicazione`.

## Verifica

Scenari `linux-pacchetti`, `linux-comandi` e `linux-strumenti`. L'elenco dei programmi è in [Programmi per Linux provati](../compat/programmi-provati.md).
