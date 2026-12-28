# 0224 — Suono per chi scrive applicazioni

- **Stato:** Approvata per delega, da rivedere
- **Data:** 2026-12-28
- **Approvata da:** Claude, su delega di Ivan Gismondi per la notte del 27 dicembre
- **Riferimenti:** decisioni [0046](0046-servizio-audio.md), [0047](0047-permessi-audio.md) e [0222](0222-kit-per-le-applicazioni.md)

## Contesto

Ogni applicazione può già suonare, e con il permesso `microfono` registrare. Chi usa il kit però non aveva modo di farlo: il servizio accetta solo periodi da 5 millisecondi, a 48000 campioni al secondo, attraverso una memoria condivisa.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Interfaccia | **Due livelli: `play` e `record` per un suono intero, `Output` e `Input` un pezzo alla volta** | Un avviso si suona con due righe, un gioco o un lettore controllano ogni campione |
| | Solo il livello basso | Ognuno riscriverebbe thread, conversione e lettura dei file |
| | Una libreria nota, come `cpal` e `rodio` | Non conoscono NOVA OS: andrebbero modificate e aggiornate a ogni loro versione. Si possono aggiungere sopra |
| Conversione | **Nella libreria, con un filtro, per 13 frequenze comuni** | Il servizio resta semplice, e un errore riguarda una sola applicazione |
| | Nel servizio audio | Più lavoro nel programma che deve rispettare i tempi di tutti |
| File | **Solo WAV non compresso** | Si legge in poche righe. Per i formati compressi esistono librerie in Rust, che si usano con `Output` |

## Decisione

`nova_app::sound`, nella versione 0.2.0 di `nova-app`, e un modello di progetto, `suono`: un registratore.

- Senza permesso la risposta è `Denied`, distinta da un servizio che manca, così l'applicazione può dire all'utente che cosa fare.
- Lasciare un suono in corso lo ferma, e lasciare il microfono lo spegne: non resta acceso per una dimenticanza.
- `Error` ora può crescere senza rompere i programmi. È l'unica modifica che può richiedere di correggere un'applicazione scritta con la 0.1.

## Conseguenze

- Il servizio audio e i permessi non cambiano.
- Un suono intero sta in memoria, circa 11 MB al minuto. Per quelli lunghi c'è `Output`.
- Se il servizio audio si interrompe, l'applicazione deve ripartire per suonare ancora: vale per tutte, non solo per quelle del kit.

## Verifica

- Su Linux: durata e intonazione per ogni frequenza, note troppo acute, suoni al massimo, pezzi di qualunque lunghezza, file WAV di ogni tipo accettato, errati o interrotti.
- Scenario `kit` in QEMU: il modello `suono` compilato, firmato e installato con il solo kit. Senza permesso il microfono è rifiutato. Con il permesso registra un segnale noto, che si ritrova campione per campione nel file salvato e nel suono uscito dalla scheda.
