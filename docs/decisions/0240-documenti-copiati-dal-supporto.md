# 0240 — Documenti copiati dal supporto di installazione

- **Stato:** Scelte prese durante la delega della notte del 27 dicembre, da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** specifica, REV6; decisioni [0082](0082-supporto-di-installazione.md), [0193](0193-riparazione-che-elimina.md) e [0216](0216-riparazione-guidata.md), che completa

## Contesto

La riparazione guidata non aveva un posto in cui copiare i documenti. Chi ha un solo computer, e quello non parte, non poteva salvarli prima di riparare.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Quando si può fare | Subito, con qualunque danno, prima di ogni correzione | È l'operazione più prudente: il disco si legge soltanto |
| Dove si copia | Su un disco USB scelto dall'utente, in una cartella nuova | I file già presenti non cambiano. Gli altri dischi interni possono essere di un altro sistema |
| Dischi USB | Il programma li riceve solo quando l'utente li cerca, e li chiude dopo la copia | Finché non servono restano intatti, come prima |
| Che cosa si copia | La cartella con i documenti di tutti gli utenti, e i file che hanno perso il nome | Applicazioni e impostazioni si reinstallano. Tra le impostazioni c'è ciò che serve a controllare le password: su una chiavetta sarebbe esposto |
| Copia interrotta | La cartella si chiama «(incompleto)» fino alla fine | Una copia a metà non deve sembrare completa |
| Dischi proposti | FAT, exFAT ed ext4. NTFS si vede ma non si sceglie. Un disco con NOVA OS non compare | NTFS si può solo leggere, e su un altro sistema nessuno si aspetta file nuovi |
| Password | Non si chiede | I documenti sul disco non sono cifrati: chi ha il computer e un supporto li legge comunque. Chiederla darebbe un'idea falsa di protezione |

## Alternative

- **Copiare tutto il volume dei dati.** Più completo, ma porta fuori dal computer anche i dati per controllare le password.
- **Scegliere utenti e cartelle.** Utile con un disco USB piccolo. Con un disco danneggiato però le cartelle possono non leggersi: per ora si copia tutto, e ciò che non ci sta viene detto.

## Conseguenze

- Chiunque avvii il computer da un supporto può copiare i documenti di tutti. Era già possibile con un altro sistema: lo impedirà solo la cifratura del disco, che manca.
- `nova-rescue` risponde a una richiesta dell'assistente, che prima riceveva e basta.
- L'assistente contiene anche il codice che scrive su FAT ed exFAT.

## Verifica

Vedi [Supporto di installazione](../boot/supporto.md#prove).
