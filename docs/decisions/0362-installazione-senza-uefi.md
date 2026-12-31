# 0362 — Installazione sul disco dei computer senza UEFI

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 30 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** decisioni [0003](0003-limine.md), [0291](0291-chiavetta-per-computer-senza-uefi.md) e [0357](0357-installazione-cifrata.md)

## Contesto

Dalla [0291](0291-chiavetta-per-computer-senza-uefi.md) la chiavetta parte anche nei computer con il solo firmware tradizionale, chiamato BIOS. Da lì però non si poteva installare NOVA OS sul disco. Quel firmware esegue il primo settore del disco e non conosce le partizioni: chi lo occupa decide quale sistema parte.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Programma di avvio | Limine, nella stessa versione già usata | Resta il loader predefinito |
| Supporto | Uno solo per tutti i computer. Contiene anche il programma del primo settore, con la sua impronta | Chi lo prepara non sa dove si userà |
| Come si sceglie | Il kernel dice se è partito senza UEFI. Solo in quel caso si scrive il primo settore | Con UEFI l'installazione non cambia in nulla |
| Dischi con altro | **Solo tutto il disco**, mai accanto a un altro sistema. L'assistente lo spiega e non lascia scegliere | Il programma di avvio è uno per disco: l'altro sistema non partirebbe più |
| Ordine delle scritture | Il primo settore per ultimo | Se l'installazione si interrompe, il disco non parte a metà |
| Versioni del sistema | Sempre il primo posto, anche quando si reinstalla | Manca `nova-boot-selector`, che è un programma UEFI |
| Aggiornamenti | **Non disponibili** in questi computer | Una versione nuova finirebbe nel secondo posto e non partirebbe mai |
| Riparazione | Il programma di avvio si riscrive solo se manca. Se ce n'è un altro e il disco contiene altre partizioni, la reinstallazione si rifiuta | Può essere quello di un altro sistema |
| Documenti cifrati | Come con UEFI | La frase la chiede il sistema, non il firmware |

## Alternative

- **Riscrivere `nova-boot-selector` per il BIOS.** Darebbe aggiornamenti e ritorno alla versione precedente, ma chiede codice a 16 bit che nessun altro componente usa. Resta tra le voci da fare come aggiornamenti senza UEFI.
- **Aggiornare sul posto l'unica versione.** Un'interruzione lascerebbe il computer senza sistema.
- **Affiancare un altro sistema con un menu.** Limine potrebbe avviarlo, ma va provato con i sistemi veri, e un errore toglierebbe l'accesso a dati altrui.

## Conseguenze

- Un computer senza UEFI riceve le correzioni solo reinstallando dal supporto, che conserva i dati.
- Senza UEFI non c'è Secure Boot: niente controlla il programma di avvio, il kernel e la sua configurazione. Da lì in poi il volume del sistema si controlla come negli altri computer.
- Alcuni di questi firmware avviano solo il primo disco: dopo l'installazione bisogna togliere il supporto, oppure scegliere il disco dal menu di avvio.
- La descrizione del supporto passa alla versione 2: un assistente precedente non legge i supporti nuovi, e viceversa.

## Verifica

Prove di `boot/nova-installer`, `boot/nova-recovery` e `boot/nova-install-medium`: interruzione a ogni scrittura, disco con altro rifiutato prima di scrivere, programma troppo grande o rovinato, reinstallazione sempre nel primo posto con i dati intatti.

Scenari `supporto-bios`, `installazione-bios` e `recupero-bios`, in un computer simulato con firmware SeaBIOS, senza porte PCI Express, con processore Core 2 Duo, disco SATA e supporto su una chiavetta USB 2.0. Mai provato su un computer fisico.
