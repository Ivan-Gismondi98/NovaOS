# 0293 — Wi-Fi: ricerca, collegamento e WPA2

- **Stato:** Da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** il responsabile del progetto ha approvato il piano del Wi-Fi e le prime quattro tappe il 29 dicembre 2026. Le scelte qui sotto sono proposte con la prima
- **Riferimenti:** Fase 10 della roadmap; specifica, cap. 13.5; decisione [0181](0181-schede-di-rete-intel.md)

## Contesto

NOVA OS usa la rete solo con il cavo. Per collegarsi a una rete Wi-Fi servono, oltre al driver della scheda, la ricerca delle reti, l'accordo sulle chiavi e la cifratura dei dati. Questa parte è uguale per ogni scheda che lascia il lavoro al computer.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove | Una libreria, `network/nova-wifi`, senza radio e senza orologio | Si prova per intero su Linux, anche con dati alterati |
| Protocollo | Scritto nel progetto | Le librerie Rust trovate non sono pronte: `supplicant-rs` dichiara di non funzionare ancora, `ieee80211` si definisce sperimentale |
| Cifratura e firme | Librerie di RustCrypto | Mature, già usate dal progetto e con licenza permissiva |
| Protezioni ammesse | WPA2 con password e CCMP; reti aperte su richiesta esplicita | WEP e TKIP sono superati. L'accesso aziendale è rimandato dalla specifica |
| Router con WPA2 e TKIP insieme | Rifiutato | I messaggi diretti a tutti userebbero TKIP |
| Dati | Cifrati dal processore | Vale per ogni scheda, e la chiave resta nel programma che la usa |
| Messaggi divisi in parti o raggruppati | Rifiutati | Non sono necessari alle velocità di base, e sono la base di attacchi noti |
| Rinnovo della chiave principale | Si chiude e ci si ricollega | Raro, spento in modo predefinito in `hostapd`; gestirlo male riaprirebbe attacchi noti |

## Alternative

- **`wpa_supplicant`:** completo e molto usato, ma in C. Contrario alla regola del solo Rust.
- **Affidare la cifratura alla scheda:** meno lavoro per il processore, ma diverso per ogni modello. Si potrà aggiungere se le misure su un computer vero lo richiedono.

## Conseguenze

- Il protocollo è codice nuovo in un punto delicato: prima della distribuzione serve la revisione di un esperto.
- Chi ha un router su «WPA/WPA2 misto» deve cambiarne l'impostazione.
- WPA3 userà gli stessi messaggi, con un altro modo di ricavare la chiave iniziale.

## Verifica

`cargo test -p nova-wifi` e i bersagli `wifi-reti` e `wifi-collegamento`: vedere [Prove](../network/wifi.md#prove). Il confronto con un router reale, `hostapd` su Linux, è la seconda tappa.
