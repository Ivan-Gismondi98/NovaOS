# 0062 — Servizio grafico

- **Stato:** Tappa e scelte principali approvate; dettagli proposti, da approvare con la pull request
- **Data:** 26 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 12: tappa 12.5, disegno sul processore, un solo servizio grafico
- **Riferimenti:** specifica, cap. 17; Fase 12; decisioni [0050](0050-finestre.md), [0055](0055-schermi.md) e [0058](0058-disegno-su-nova-os.md)

## Contesto

Protocollo delle finestre, driver degli schermi e librerie di disegno esistevano, ciascuno provato da solo. Mancava il programma che li unisce: riceve le finestre, compone lo schermo e resta in piedi quando un'applicazione sbaglia.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Struttura | `nova-graphics-server` contiene solo canali e memorie; disegno e regole restano in librerie senza accesso al sistema | La parte più complessa si prova su Linux, e le immagini si confrontano |
| Motore di disegno | Estratto dal prototipo in `nova-renderer`, usato da entrambi | Un solo codice: ciò che si approva nel prototipo è ciò che si vede |
| Composizione | Dalla finestra davanti verso il fondo, una riga alla volta, solo nelle zone cambiate | Ciò che è coperto non si calcola |
| Barre, bordi e ombre | Disegnati una volta e conservati | Il testo è la parte più lenta e cambia di rado |
| Contenuto trasparente | Sotto si vede il colore del tema, mai la finestra dietro | Una finestra non deve poter imitare o rivelare ciò che sta sotto. La trasparenza dei temi arriverà come scelta del sistema |
| Lettura delle immagini | Copiate riga per riga dalla memoria del programma, mai usate sul posto | Il programma può modificarle in ogni momento |
| Ritmo | Al massimo un'immagine per aggiornamento dello schermo; `Shown` dopo averla consegnata alla scheda | Chi disegna senza sosta non occupa il processore per immagini che nessuno vede |
| Accesso | Solo chi avvia le sessioni riceve un canale di controllo, da cui ottiene un canale per ogni programma | Un'applicazione non può creare canali per altri né raggiungere il driver |
| Driver interrotto | Le finestre restano; il servizio chiede un nuovo driver e ridisegna tutto | Un guasto della scheda non deve far perdere il lavoro |
| Ingrandimento | 100, 150 o 200% secondo i punti per pollice dichiarati dallo schermo | Valori semplici, finché non ci saranno le impostazioni |
| Istruzioni | SSE2, come nella decisione 0058 | Immagini identiche su ogni computer |

## Conseguenze

- `vello_cpu`, `parley` e `zune-jpeg` entrano in un componente del sistema: l'[elenco delle licenze](../../LICENSES/prototipo-grafico.md) indica quali librerie ne fanno parte.
- Il servizio può occupare circa 100 MiB, sufficienti per uno schermo 4K con il suo sfondo. Le immagini delle finestre contano invece nel limite di ciascun programma.
- Se il servizio stesso si interrompe, il gestore lo riavvia ma i programmi perdono le finestre: il recupero riguarda la tappa 12.7.
- La sessione può avere un servizio in più.

## Verifica

Scenario `finestre` e prove di `nova-compositor`. La ripresa dopo un driver interrotto non è ancora provata. Uso e limiti sono in [Finestre](../display/finestre.md).
