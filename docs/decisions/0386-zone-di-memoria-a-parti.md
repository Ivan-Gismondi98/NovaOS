# 0386 — Zone di memoria grandi cambiate a parti, e tastiera con la precedenza

- **Stato:** Da rivedere
- **Data:** 31 dicembre 2026
- **Approvata da:** proposta durante il lavoro notturno delegato il 30 dicembre 2026
- **Riferimenti:** Fasi 3, 4 e 9 della roadmap; decisioni [0005](0005-memoria.md), [0049](0049-tempo-reale-per-l-audio.md) e [0067](0067-programmi-linux.md)

## Contesto

Mentre NOVA Browser avviava un motore, in una prova un indirizzo scritto con la tastiera si è fermato a metà. I driver di tastiera e mouse si risvegliavano tutti insieme con un ritardo fino a 193 ms. La coda di una tastiera VirtIO contiene circa 15 tasti: oltre, si perdono. Prima di perderli, chi scrive vede il testo fermarsi.

Le cause trovate sono due:

- il kernel aggiungeva, toglieva o cambiava una zona di memoria tutta in una volta, tenendo il blocco del processo. Con un blocco gli interrupt attendono, e un motore del browser usa zone di decine di MiB;
- i driver di tastiera e mouse VirtIO e PS/2 attendevano il proprio turno come un programma qualsiasi. Quello USB passava già davanti, per l'audio.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Lavoro sotto il blocco | Al massimo 64 pagine, poi il blocco si libera | Tra una parte e l'altra arrivano gli interrupt e proseguono gli altri thread |
| Zone a metà | Chi cambia le zone tiene un turno dall'inizio alla fine | Nessun altro può riusare, togliere o copiare una zona incompleta |
| Attesa del turno | Il thread cede il processore | L'attesa può essere lunga |
| Pagine tolte | Tornano libere quando tutti i processori le hanno dimenticate. La loro conferma si attende senza blocco e con gli interrupt attivi | Prima, chi attendeva la conferma fermava anche la propria tastiera |
| `fork` | Tiene il turno del processo copiato | La copia contiene ogni zona per intero |
| Fine di un processo | Le pagine tornano libere a gruppi, fuori dal blocco | Chiudere un programma grande non ferma gli altri |
| Tastiera, mouse e touchpad VirtIO e PS/2 | In tempo reale, come quelli USB | Fanno poco lavoro, ma va fatto subito. Vale il limite dell'80% di un processore già stabilito |

## Alternative

- **Allungare la coda dei tasti:** non se ne perderebbero, ma il testo si fermerebbe lo stesso.
- **Lasciare gli interrupt attivi sotto il blocco:** un gestore potrebbe attendere un blocco preso dal codice che ha interrotto, e il processore si fermerebbe per sempre.
- **Un blocco per ogni zona:** permetterebbe di cambiarne due insieme, ma due richieste sugli stessi indirizzi diventerebbero difficili da ordinare.

## Conseguenze

- Due thread dello stesso programma non cambiano zone nello stesso momento, come prima. Possono però usare la memoria, anche per la prima volta.
- Mentre un thread cambia i permessi di una zona, un altro può trovarne una parte con quelli nuovi e una con i vecchi. Valgono tutti quando la chiamata finisce.
- Il gestore dei dispositivi deve poter concedere il tempo reale anche per far partire i driver di input. Nel sistema può già.
- Le zone dei dispositivi e della [memoria condivisa per i dispositivi](../kernel/memoria-condivisa.md) si aggiungono e tolgono ancora in una volta sola.

## Verifica

Misure in QEMU senza KVM con contatori provvisori, tolti dopo l'uso, mentre partono i motori dello scenario `browser-siti`. Il tempo di un'emulazione vale come confronto, non come previsione per un computer.

| | Prove | Ritardo massimo dei driver di input |
|---|---|---|
| Prima | 1 | 193 ms |
| Solo zone a parti | 1 | 277 ms, senza un blocco lungo che lo spieghi |
| Zone a parti e tempo reale | 2 | 57 e 56 ms |

Togliere una zona teneva gli interrupt spenti fino a 154 ms, ora meno di 15. Il massimo rimasto è di circa 75 ms e riguarda le parti da aggiungere, le cui pagine vanno azzerate. Il servizio grafico, che disegna senza scheda grafica, impiega ancora circa 200 ms per alcuni giri: il testo può comparire tardi, ma i tasti restano in attesa.

Lo scenario `servizi`, e `arm64-servizi`, hanno prove nuove con più thread: si contendono la stessa zona in tre modi, la tolgono e ne cambiano i permessi mentre altri chiedono memoria, e una zona condivisa compare e scompare durante quaranta copie del processo. Falliscono togliendo il turno, togliendolo solo alla copia, registrando le pagine condivise dopo averle prenotate, o liberando le pagine prima che i processori le dimentichino. Quest'ultimo difetto si vede solo su x86-64: su ARM64 già la rimozione di ogni pagina raggiunge tutti i processori.

Mai provato su un computer fisico.
