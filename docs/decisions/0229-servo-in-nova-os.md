# 0229 — Servo in NOVA OS

- **Stato:** Approvata per la strada A. Il porting nativo, strada B, richiede un'altra approvazione
- **Data:** 2026-12-28
- **Approvata da:** Il Señor
- **Riferimenti:** specifica, cap. 22; decisione [0089](0089-motore-e-nome-del-browser.md); [studio su Servo](../browser/studio-servo.md)

## Contesto

Servo è il motore approvato, isolato dal resto del sistema. La decisione 0089 prevedeva di portarlo su NOVA OS con un compilatore C++. Lo studio ha mostrato una seconda strada: eseguirlo com'è, nel traduttore dei programmi per Linux.

## Alternative

| Alternativa | A favore | Contro |
|---|---|---|
| **A. Motore come programma Linux isolato, interfaccia in Rust per NOVA OS** | Funziona già in parte. Il motore si aggiorna senza modificarlo. Un processo per scheda, senza alcun accesso a file e servizi | Porta con sé librerie in C e C++: `glibc`, `fontconfig` e, finché non si sostituisce, Mesa. L'eccezione della 0089 riguardava solo SpiderMonkey |
| B. Motore portato su NOVA OS | Nessuna libreria di Linux. Meno memoria | Servono un compilatore e una libreria C++ per NOVA OS, e modifiche a decine di librerie, da ripetere a ogni versione |
| C. A per arrivare a un browser che si usa, poi B | Il lavoro sull'interfaccia vale per entrambe | L'eccezione al solo Rust resta più ampia per un periodo |

## Decisione

Si comincia dalla strada **A**. Le librerie C e C++ di Servo sono ammesse **solo nel motore isolato**: è un'estensione dell'eccezione della decisione 0089, e non vale per nessun'altra parte. Il browser, circa 330 MB, **si installa a parte** e non fa parte del sistema di base.

L'interfaccia, le schede, i permessi, le password e la rete restano programmi in Rust di NOVA OS. Il motore riceve solo pagine e azioni, e restituisce immagini.

La rete passa dal processo del browser, non dal motore: chi violasse il motore con una pagina non raggiungerebbe altri siti né la rete locale.

## Tappe

Ognuna con il proprio piano operativo, una PR e un'approvazione.

1. **Motore**: programma che riceve un indirizzo e azioni e restituisce immagini, in un pacchetto a parte. Prova: una pagina nella memoria condivisa, senza file.
2. **Finestra**: barra degli indirizzi, avanti, indietro, scorrimento, clic e testo.
3. **Rete e siti**: richieste fatte dal browser, certificati, cookie separati per sito, siti reali da NOVA OS.
4. **Schede isolate e permessi per sito**, un processo per scheda.
5. **Preferiti, cronologia, scaricamenti, navigazione privata.**
6. **NOVA Web Shield e RustyVault**, quest'ultimo solo dopo la revisione della sua cifratura.

## Verifica

Solo quella dello studio: una pagina di prova in NOVA OS, anche in una finestra con clic e testo, e sei siti su Linux. In NOVA OS il passaggio a una seconda pagina non riesce, per il limite di 32 thread per processo.
