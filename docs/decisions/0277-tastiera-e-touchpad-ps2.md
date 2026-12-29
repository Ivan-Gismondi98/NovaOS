# 0277 — Tastiera e touchpad PS/2

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 29 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** Fase 7 della roadmap; decisione [0057](0057-dispositivi-di-input.md)

## Contesto

La tastiera interna di quasi tutti i portatili, e il touchpad di quelli meno recenti, passano dal controller PS/2. NOVA OS usava solo tastiere USB e virtuali: su un portatile non si sarebbe potuto scrivere nemmeno la password. Il controller non è un dispositivo PCI e si usa con due porte del processore, che un programma non può raggiungere.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Driver | In un programma isolato, come gli altri | Il kernel non contiene driver |
| Accesso alle porte | Il kernel presenta il controller come un dispositivo e offre due chiamate, `ReadPort` (47) e `WritePort` (48), che valgono solo per quello | Il programma non riceve porte del processore, e non può indicarne altre |
| Comandi pericolosi | Il kernel accetta un elenco di comandi, senza quelli che riavviano il computer o cambiano la gestione della memoria | Lo stesso controller comanda anche quelle funzioni |
| Programma | Lo stesso dei dispositivi VirtIO, `nova-input-driver` | Protocollo e consegna sono identici |
| Arrivo dei dati | Il driver legge lo stato ogni millisecondo durante l'uso, ogni 8 a riposo | Gli interrupt di queste linee richiederebbero al kernel un secondo meccanismo. Il controller conserva un solo byte, ma il dispositivo aspetta a inviare il successivo |
| Touchpad | Come un mouse, con rotellina e cinque pulsanti se li dichiara | È la modalità comune a tutti. I gesti richiedono i protocolli dei singoli produttori |

## Alternative

- **Un driver nel kernel**, come in altri sistemi. Più semplice, ma contrario alla struttura del progetto.
- **Contare sull'emulazione del firmware.** È quella che trasforma una tastiera USB in PS/2, non il contrario.

## Conseguenze

- `nova-abi` ha due chiamate nuove.
- Sui computer senza controller PS/2 non cambia nulla: il kernel non lo rileva.
- A riposo il driver si sveglia 125 volte al secondo. È un costo piccolo, da misurare su un portatile a batteria.

## Verifica

Prove su Linux di controller, tasti e movimenti, con byte persi e risposte errate. Lo scenario `ps2` aziona la tastiera e il mouse PS/2 di QEMU. Mai provato su un computer fisico.
