# 0006 — Interrupt, orologio e timer

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, Milestone 2; DO, cap. 6 (Fase 4)

## Contesto

La Fase 4 chiede controller degli interrupt, orologio monotono, attese con scadenza e separazione tra lavoro immediato e rinviato. Gli altri processori si avviano solo quando il primo è stabile.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Controller | APIC locale, usato tramite memoria; i due 8259 vengono spenti | Presente su ogni processore x86-64 e in QEMU |
| Orologio | Contatore ACPI (PM timer), esteso a 64 bit dal kernel | Frequenza fissata dalla specifica ACPI: non serve misurarla |
| Scadenze | Timer dell'APIC, un interrupt solo quando serve | Il processore resta fermo tra una scadenza e l'altra |
| Frequenza del timer | Misurata all'avvio con il contatore ACPI, valore centrale di cinque misure | Varia da macchina a macchina |
| Timer in attesa | Coda fissa: 64, più uno per thread dalla [decisione 0008](0008-thread-e-scheduler.md) | Si legge durante un interrupt, dove non si può allocare |
| Lavoro rinviato | Coda fissa di 64, eseguita con gli interrupt abilitati | I gestori restano brevi |
| Tabelle ACPI | Lettore proprio e limitato: FADT e MADT | Poche righe senza `unsafe`; l'interprete completo di ACPI non serve ancora |

La descrizione è in [Interrupt e tempo](../kernel/interrupt-e-tempo.md).

## Alternative

- **Contatore del processore (TSC) come orologio:** molto più rapido, ma affidabile solo se il processore lo dichiara costante. QEMU senza KVM non lo dichiara, quindi oggi non si potrebbe provare. Si può aggiungere senza cambiare il resto: lo fa la [decisione 0299](0299-orologio-rapido.md).
- **HPET:** più preciso, ma spesso disattivato sui computer recenti.
- **Modalità x2APIC:** necessaria oltre 255 processori. La versione di QEMU in uso la offre solo con KVM, quindi non è provata: se il firmware l'ha già attivata, il kernel si ferma con un messaggio.
- **Interrupt periodico:** più semplice, ma risveglia il processore anche senza motivo.
- **Crate `acpi`:** completo, ma molto più ampio di ciò che serve ora.

## Conseguenze

- Una macchina senza contatore ACPI non avvia il kernel.
- Leggere l'orologio richiede un accesso a un dispositivo, circa un microsecondo.
- Il contatore a 24 bit ricomincia ogni 4,7 secondi: il kernel lo legge almeno ogni 1,2 secondi. Con gli interrupt disabilitati più a lungo di un giro, l'orologio resterebbe indietro.
- L'I/O APIC non è configurato: arriverà con il primo dispositivo che lo richiede, nella Fase 7.

## Verifica

I test di `nova-acpi` e `nova-time` girano su Linux. Lo scenario `tempo` confronta l'orologio con quello della scheda madre e controlla ordine, annullamento e limiti dei timer.
