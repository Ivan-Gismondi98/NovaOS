# 0013 — Gestore dei dispositivi e dichiarazione dei driver

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 11.5; DO, cap. 6 (Fase 7)

## Contesto

La specifica approva un Device Manager, un framework per i driver e una dichiarazione verificabile per ciascuno. Restano da scegliere formato, collocazione e comportamento in caso di errore.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Collocazione | Programma senza privilegi, separato dal gestore dei servizi | Un suo errore non tocca il kernel; i dispositivi richiedono regole proprie |
| Dichiarazione | Solo campi che il sistema controlla o applica | Un dato non verificato darebbe una falsa sicurezza |
| Formato | Binario, con versione, limiti fissi e rifiuto dei valori sconosciuti | Pochi controlli e nessuna libreria esterna |
| Scelta del driver | Modello preciso prima della classe | Un driver generico resta disponibile come alternativa |
| Controllo | Richiesta periodica con il limite dichiarato dal driver | Riconosce anche un driver bloccato, non solo uno interrotto |
| Riavvii | Stesse regole dei servizi | Un solo comportamento da conoscere |
| Richieste | Una alla volta | Semplice da verificare; da rivedere con misure sui dispositivi veloci |

La descrizione è in [Gestore dei dispositivi e driver](../drivers/gestore-dei-dispositivi.md).

## Alternative

- **Gestore unico per servizi e driver:** meno programmi, ma più responsabilità nello stesso punto.
- **Dichiarazione in formato testo, come TOML:** più leggibile, ma richiede un interprete in un programma che decide gli accessi. Il testo potrà diventare la forma sorgente, convertita quando si crea il pacchetto.

## Conseguenze

- La specifica elenca altri campi: firmware, licenza, provenienza, dipendenze, sospensione e ripresa. Si aggiungeranno quando il sistema potrà usarli.
- I client devono saper ripetere una richiesta interrotta.

## Verifica

Test di `nova-driver-manifest` e scenario `driver`.
