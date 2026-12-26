# 0064 — Archivi di pacchetti e aggiornamenti delle applicazioni

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 40; roadmap, Fase 14; decisioni [0060](0060-formato-dei-pacchetti.md) e [0061](0061-installazione-dei-pacchetti.md)

## Contesto

I pacchetti si installano da un file. La specifica chiede archivi firmati, dipendenze risolte e aggiornamenti.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Forma dell'archivio | **Una cartella di file con un indice firmato** | La pubblica qualsiasi server; non serve un servizio da gestire |
| | Servizio con un proprio protocollo | Altro codice esposto alla rete, senza un vantaggio attuale |
| | Il formato TUF completo | Più ruoli e chiavi, utili quando più persone gestiranno un archivio pubblico |
| Fiducia | **Due firme: chi gestisce l'archivio firma l'indice, chi produce l'applicazione il pacchetto** | L'archivio non può alterare le applicazioni già installate |
| | Solo quella dell'archivio | Una sola chiave rubata basterebbe a sostituire ogni applicazione |
| Indici vecchi | **Numero crescente e scadenza** | Un server non può nascondere a lungo un aggiornamento |
| Trasporto | **HTTP** | Contenuto già firmato; nessuna libreria nuova |
| | HTTPS | Nasconde anche che cosa si scarica: serve una libreria TLS da scegliere |
| Chi scarica | **Una libreria nel programma dell'utente** | La rete resta fuori dal servizio che modifica le applicazioni |
| | Il servizio dei pacchetti | Il componente più delicato riceverebbe dati dalla rete |

## Decisione

Come descritto in [Archivi](../apps/archivi.md).

## Conseguenze

- Il programma con cui l'utente sceglierà le applicazioni (RustyStore, nome provvisorio) userà questa libreria e avrà bisogno del permesso di rete.
- Prima di un archivio pubblico servono la connessione cifrata e la sostituzione delle chiavi.
- Nessuna dipendenza esterna nuova.

## Verifica

Prove di `applications/nova-repository`, `applications/nova-repository-client` e `tools/nova-dev`; `cargo nova run --scenario archivio`.
