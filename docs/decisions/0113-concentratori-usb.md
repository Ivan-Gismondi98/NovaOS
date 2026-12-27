# 0113 — Concentratori USB

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** DO, Fase 7; decisioni [0110](0110-tastiere-e-mouse-usb.md) e [0111](0111-dischi-usb.md); specifiche USB 2.0, cap. 11, USB 3.2, cap. 10, e xHCI 1.2

## Contesto

Molti computer collegano le porte frontali, la tastiera interna o le prese di uno schermo attraverso un concentratore. Senza riconoscerlo quei dispositivi non funzionano.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Processi | **Nel driver del controller** | Il controller deve sapere da quali porte passa ogni dispositivo: la stessa parte del driver decide entrambe le cose |
| | Un driver per ogni concentratore | Dovrebbe comunque chiedere al driver del controller di fare quasi tutto |
| Avvisi | **Si chiedono di nuovo solo dopo aver esaminato i precedenti** | Un concentratore difettoso non può accumulare lavoro |
| | Più richieste sempre in corso | Nessun vantaggio: i cambiamenti sono rari |
| Ordine dei lavori | **Un esame di un concentratore, poi un altro lavoro in attesa** | Un concentratore che segnala di continuo non impedisce di riconoscere gli altri dispositivi |

## Decisione

Il driver `usb` riconosce i concentratori, anche uno dopo l'altro, e tratta le loro porte come quelle del controller. Il registro indica il percorso: `8.2.3` è la porta 3 del concentratore collegato alla porta 2 di quello collegato alla porta 8 del controller.

Quando un concentratore viene tolto, il driver toglie prima i dispositivi più lontani. I tasti premuti risultano rilasciati e i canali dei dischi si chiudono.

Al massimo quattro concentratori insieme, cinque in fila (limite del controller) e quindici porte ciascuno.

## Conseguenze

- QEMU simula solo concentratori della versione 1.1. **Quelli delle versioni 2 e 3 sono scritti secondo le specifiche e provati solo nelle parti che non richiedono il dispositivo.**
- Una porta della versione 3 finita in errore non viene recuperata: il dispositivo va ricollegato.
- Il consumo di corrente delle porte non viene controllato.

## Verifica

Prove di `drivers/nova-usb` e `drivers/nova-xhci` su Linux; scenari `usb` e `chiavetta` in QEMU.
