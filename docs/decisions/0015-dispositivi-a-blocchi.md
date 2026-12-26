# 0015 — Dischi e protocollo a blocchi

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 11.5 e 12.3; DO, cap. 6 (Fasi 7 e 8)

## Contesto

La Fase 7 richiede driver per dispositivi virtuali e la Fase 8 un'astrazione dei dischi. Il primo disco è quello VirtIO di QEMU.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Protocollo | Unico per tutti i dischi (`nova-block`), separato dal driver | Il filesystem non deve conoscere il tipo di disco |
| Operazioni | Descrizione, lettura, scrittura, svuotamento | Sono il minimo comune; TRIM e altro si aggiungeranno con una nuova versione |
| Unità | Settori da 512 byte, uno per messaggio | Semplice da verificare e nei limiti attuali dei messaggi |
| Durata delle scritture | Garantita solo dopo uno svuotamento | È il comportamento dei dischi reali: nasconderlo porterebbe a perdere dati |
| Errore del disco | Risposta `FAILED`, il driver continua | Un settore guasto non deve fermare gli altri |
| Risposta incoerente | Il driver termina e viene riavviato | Lo stato del dispositivo non è più noto |

## Conseguenze

- Un settore per messaggio è **lento**. La Fase 8 inizierà dalla memoria condivisa tra programmi, che cambierà lettura e scrittura del protocollo: vedere la decisione [0017](0017-trasferimenti-dei-dischi.md).
- Il driver usa una richiesta alla volta.
- I dischi con settori da 4096 byte funzionano solo se accettano richieste da 512.

## Alternative

- **Messaggi più grandi:** richiedono comunque due copie per ogni dato.
- **Driver dentro il filesystem:** meno passaggi, ma un errore del driver fermerebbe anche i file.

## Verifica

Test di `nova-block` e scenario `disco`, con controllo del contenuto finale dall'esterno della macchina virtuale.
