# 0085 — Diagnostica locale

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** REV6, cap. 4; roadmap, Fase 15; decisione [0025](0025-programma-iniziale.md)

## Contesto

La roadmap chiede una diagnostica locale. Oggi il motivo per cui un servizio manca, o un dispositivo non funziona, si legge solo sulla porta seriale.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi raccoglie | **Il programma iniziale** | Conosce già dispositivi, driver e servizi: nessun altro deve ricevere accessi nuovi |
| | Un servizio dedicato | Dovrebbe poter interrogare tutti gli altri |
| Forma | **Testo leggibile** | Chi lo mostra ad altri deve poter controllare che cosa contiene |
| Contenuto | **Nessun dato personale o identificativo** | La specifica esclude la telemetria. Un dato in meno si può sempre aggiungere, uno di troppo non si può ritirare |
| Conservazione | **Solo l'ultimo avvio** | Occupa poco, e la storia sta già nel registro delle operazioni |

## Decisione

Come descritto in [Diagnostica locale](../services/diagnostica.md).

## Conseguenze

- L'elenco dei dispositivi senza driver aiuterà a preparare la matrice dell'hardware.
- Un avvio in più scrive un piccolo file sul disco.

## Verifica

Prove di `services/nova-diagnostics`; `cargo nova run --scenario sistema`.
