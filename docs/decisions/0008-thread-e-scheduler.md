# 0008 — Thread del kernel e scheduler iniziale

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 7 e Milestone 4; DO, cap. 6 (Fase 5)

## Contesto

La specifica decide uno scheduler ibrido con cinque classi, ma non l'algoritmo. Chiede equità, nessun thread escluso, affinità, più processori e scelte riproducibili nei test.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Critical, Realtime | Precedenza per classe, poi a turno | Latenza prevedibile |
| Limite alle classi prioritarie | 80 ms ogni 100 ms per processore, se altri attendono | Un thread prioritario bloccato in un ciclo non ferma il sistema |
| Interactive, Background, Idle | Tempo diviso in proporzione ai pesi 64, 8 e 1 | Nessun thread resta escluso, nemmeno in Idle |
| Turno | 4 ms | Compromesso iniziale, da rivedere con le misure |
| Thread pronti | Un solo elenco per tutti i processori | Bilanciamento automatico e regole più semplici da verificare |
| Regole separate dal kernel | `nova-scheduler`, senza `unsafe` né accesso all'orologio | A parità di eventi la scelta è la stessa: si prova su Linux |
| Attese | `park` e `unpark`; sopra, semafori e mutex in ordine di arrivo | Un risveglio anticipato non va perso |
| Numero massimo | 256 thread, con stack da 64 KiB | Tabelle fisse, leggibili durante un interrupt |

La descrizione è in [Thread](../kernel/thread.md).

## Alternative

- **Copiare EEVDF o CFS:** maturi, ma pensati per carichi e dimensioni molto diversi. La specifica li indica come riferimento, non come copia. L'idea del tempo virtuale pesato è comune.
- **Un elenco per processore:** più veloce con molti processori, ma richiede un bilanciamento esplicito. Si valuterà con le misure.
- **Solo priorità fisse:** più semplice, ma i thread meno importanti potrebbero non girare mai.

## Conseguenze

- Ogni scelta esamina fino a 256 posti con un unico blocco: adatto a pochi processori, da rivedere se diventa un limite.
- Un mutex non alza la priorità di chi lo tiene: un thread prioritario può attenderne uno meno importante.
- Le classi sono assegnate dal kernel. Quando esisteranno i processi, un programma non potrà scegliersi una classe prioritaria.
- Topologia, core di tipo diverso e profili di prestazioni restano per dopo.

## Verifica

I test di `nova-scheduler` simulano migliaia di turni. Lo scenario `thread` misura la suddivisione reale del tempo in QEMU.
