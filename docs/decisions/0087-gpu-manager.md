# 0087 — NOVA GPU Manager iniziale

- **Stato:** Tappa approvata; dettagli scelti per delega, da rivedere
- **Data:** 26 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 12: tappa 12.9
- **Riferimenti:** specifica, cap. 17 e Fase 12; decisioni [0055](0055-schermi.md), [0056](0056-schermo-del-firmware.md) e [0062](0062-servizio-grafico.md)

## Contesto

La specifica prevede un NOVA GPU Manager e lascia aperto il suo confine con kernel e driver. Oggi il disegno avviene sul processore e nessuna scheda fisica è supportata: non ci sono memoria video o lavori da assegnare. Mancava però una scelta tra più schede, e se il driver veniva abbandonato lo schermo restava spento.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Compiti attuali | Riconoscere le schede grafiche, sceglierne una e passare alla riserva se il suo driver viene abbandonato | Sono gli unici che oggi si possono provare |
| Forma | Una libreria usata da `nova-system` | Un programma separato avrebbe bisogno degli stessi privilegi sui dispositivi |
| Preferenza | Prima un driver del modello, poi lo schermo preparato dal firmware | Il primo ha più schermi, risoluzione modificabile e puntatore proprio |
| Riserva | Si avvia insieme al driver preferito, e nessuno la usa finché non serve | Il passaggio non dipende dal disco |
| Tempi | Il servizio grafico misura ogni immagine. Può chiederli solo chi avvia i programmi, non le applicazioni | Da essi un'applicazione potrebbe capire quando lavorano le altre |

## Alternative scartate

- **Interfaccia completa per memoria, code e sincronizzazione.** Senza una scheda su cui provarla sarebbe un'ipotesi. Spetta alla Milestone 10B, con la scelta della prima scheda fisica.
- **Uso contemporaneo di più schede.** Non è richiesto dalla Fase 12.

## Conseguenze

- Con una sola scheda, se il suo driver viene abbandonato lo schermo resta spento: dopo l'uso da parte di un driver, quello preparato dal firmware non è più affidabile.
- Il confine definitivo resta aperto, come nella specifica.

## Verifica

Prove della scelta su Linux; scenari `schermo-riserva` e `tempi-finestre`.
