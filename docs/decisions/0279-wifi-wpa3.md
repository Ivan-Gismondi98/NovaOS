# 0279 — Wi-Fi: WPA3 e messaggi di controllo protetti

- **Stato:** Da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** il responsabile del progetto ha approvato il piano del Wi-Fi e le prime quattro tappe il 29 dicembre 2026. Le scelte qui sotto sono proposte con la terza
- **Riferimenti:** Fase 10 della roadmap; specifica, cap. 13.5; decisioni [0293](0293-wifi-wpa2.md) e [0294](0294-servizio-wifi.md)

## Contesto

Con WPA2 chi registra un collegamento può poi cercare la password a tentativi, senza restare vicino alla rete. Un estraneo può anche scollegare un computer con un messaggio falso. WPA3 risolve entrambi i problemi, e la specifica lo richiede insieme a WPA2.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Scambio iniziale (SAE) | Scritto nel progetto, sui calcoli della libreria `p256` | `p256` è già nel progetto per le connessioni cifrate. Non sono state trovate librerie Rust mature per SAE |
| Curva | Solo P-256, il gruppo 19 | È l'unica che ogni router WPA3 deve avere |
| Dalla password al punto della curva | Il modo diretto se la rete lo offre, altrimenti quello più vecchio | Il primo non rivela nulla con la durata del calcolo, ma molti router non lo hanno. Nel secondo si fanno sempre 40 tentativi, per lo stesso motivo |
| Reti con WPA2 e WPA3 insieme | Sempre WPA3 | È la più robusta delle due |
| Router con lo stesso nome e il solo WPA2 | Ignorati, se un altro offre WPA3 | Un estraneo potrebbe imitare la rete per ottenere un collegamento più debole |
| Messaggi di controllo protetti | Obbligatori con WPA3, usati con WPA2 se la rete li offre | Impediscono a un estraneo di scollegare il computer |
| Chiusura non cifrata | Si chiede alla rete se è vera, e si attende un secondo | Un router riacceso non ha più le chiavi e può scriverla solo in chiaro |

## Alternative

- **Solo il modo diretto:** codice più breve, ma esclude i router WPA3 dei primi anni.
- **Reti miste con WPA2:** nessun codice in più, ma si rinuncia alla protezione proprio dove c'è già.

## Conseguenze

- `p256` non è mai stata esaminata da esperti indipendenti, come avverte la sua documentazione. Si aggiunge alla revisione chiesta dalla decisione 0293.
- Se una casa ha due router con lo stesso nome, uno WPA3 e uno solo WPA2, NOVA OS usa soltanto il primo.
- L'accesso aziendale resta fuori.

## Verifica

`cargo test -p nova-wifi`, il bersaglio `wifi-wpa3` e lo scenario `wifi`: vedere [Prove](../network/wifi.md#prove).
