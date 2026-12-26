# 0065 — Due versioni del sistema

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 39.2-39.4; roadmap, Fase 14; decisioni [0003](0003-limine.md) e [0025](0025-programma-iniziale.md)

## Contesto

La specifica approva aggiornamenti atomici con avvio di prova, controllo dei servizi essenziali e ritorno automatico. Lascia aperta la tecnica: due posti (A/B) o una equivalente.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Tecnica | **Due posti, A e B** | Semplice da provare; la versione che funziona non viene mai modificata |
| | Istantanee del filesystem | ext4 non le offre, e il loader dovrebbe leggerle |
| | Sostituzione dei singoli file | Un'interruzione lascerebbe versioni mescolate |
| Chi sceglie | **Un piccolo programma UEFI in Rust, prima di Limine** | Limine non sa contare i tentativi |
| | Le variabili del firmware | Diverse da un computer all'altro, e si consumano |
| Stato | **Partizione propria, due copie con somma di controllo** | Il programma di scelta può scriverla senza un filesystem |
| Tentativi | **2** | Un'interruzione di corrente non basta a scartare una versione buona |
| Conferma | **Quando i servizi indispensabili rispondono** | Non richiede che qualcuno entri |

## Decisione

Come descritto in [Versioni del sistema](../boot/versioni-del-sistema.md).

## Conseguenze

- Il sistema occupa due volte il proprio spazio.
- Servizi e programmi stanno in un volume diverso dai dati. Con un solo volume, come nelle altre prove, non cambia nulla.
- Il protocollo di avvio passa alla versione 3, con la partizione di origine del kernel.
- Il kernel sa riavviare il computer. Lo chiede solo il programma iniziale.
- NOVA Boot Manager potrà partire da `nova-boot-selector`.
- Riguarda solo QEMU: bootloader e partizioni di un computer vero richiedono un'autorizzazione esplicita.

## Verifica

Prove di `boot/nova-boot-slots`; `cargo nova run --scenario versione-nuova` e `--scenario versione-errata`.
