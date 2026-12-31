# 0373 — VSCodium in italiano, con Git ed estensioni da un file

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 31 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** decisioni [0327](0327-codice-in-comune-tra-i-processi.md) e [0328](0328-terminali-creati-dai-programmi-linux.md), [VSCodium](../apps/vscodium.md)

## Contesto

VSCodium in NOVA OS apriva una cartella, modificava un file e avviava una shell. Git, estensioni e debug non erano stati provati, e l'interfaccia era in inglese.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Lingua | Italiano dal primo avvio, con la raccolta che Microsoft pubblica per lo stesso editor, licenza MIT | NOVA OS è in italiano |
| Versione della raccolta | 1.131.0, l'ultima che VSCodium 1.143 accetta. Quella seguente, 1.148.0, vuole un editor più nuovo | Ciò che è nato dopo resta in inglese |
| Dove sta | Tra le estensioni comprese nel pacchetto, con l'elenco delle lingue già scritto | L'editor scrive quell'elenco durante il primo avvio, troppo tardi per usarlo |
| Git | Quello di Ubuntu, già nel pacchetto per il terminale | L'editor lo trova da solo |
| Estensioni nuove | Da un file `.vsix`, con il comando dell'editor | Il pacchetto non chiede la rete |
| Debug | **Non disponibile**, resta tra le cose da fare | Il componente che esegue il debug di JavaScript usa WebAssembly, che in VSCodium manca senza memoria scrivibile ed eseguibile |

## Alternative

- **Permettere memoria scrivibile ed eseguibile a questo programma.** Darebbe debug e più velocità, ma toglierebbe una protezione che vale per tutte le applicazioni.
- **Concedere la rete per il catalogo delle estensioni.** È una scelta dell'utente sui dati che escono: resta da proporre a parte.
- **Modificare il componente del debug perché usi un interprete.** Il programma non sarebbe più quello ufficiale.

## Conseguenze

- Il pacchetto cresce di circa 3 MB.
- La voce dell'avanzamento si divide in due: Git ed estensioni da un file, provate in VSCodium, e ciò che manca, cioè il debug, e tutto in RSCode, il cui pacchetto non contiene ancora Git.
- Le estensioni che usano WebAssembly non si avviano. L'editor lo scrive nel proprio registro, non sullo schermo.

## Verifica

Scenario `codium-git`: in una cartella seguita da Git una persona modifica una lettera, la registra dal pannello dell'editor e installa un'estensione da un file. Dopo lo spegnimento Git, su Linux, legge dal disco le due versioni e il testo modificato. L'estensione installata ha scritto il suo file nella cartella.

Lo scenario `codium` ripete ciò che funzionava prima, con il pacchetto nuovo. Mai provato su un computer vero.
