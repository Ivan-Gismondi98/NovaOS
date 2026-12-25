# Inventario delle licenze

Ultimo aggiornamento: 26 dicembre 2026.

## Licenza di NOVA OS

Non ancora scelta: vedere A-01 nel [registro delle decisioni](../docs/decisions/README.md). I testi delle licenze saranno aggiunti in questa cartella dopo la scelta.

## Componenti di terze parti inclusi o collegati

Nessuno: `nova-dev`, l'unico crate presente, usa solo la libreria standard di Rust.

| Componente | Versione | Licenza (SPDX) | Fonte ufficiale | Uso | Modifiche locali | Verificato il |
|---|---|---|---|---|---|---|

## Strumenti di sviluppo

Gli strumenti installati sul computer sono nel [registro degli strumenti](../docs/development/strumenti.md). Vanno distinti dai componenti distribuiti con il sistema, perché gli obblighi possono essere diversi. Qui si registrano quelli usati solo dalla CI.

| Strumento | Versione | Licenza (SPDX) | Fonte ufficiale | Uso | Verificato il |
|---|---|---|---|---|---|
| `actions/checkout` | 7.0.1, fissata per commit | MIT | https://github.com/actions/checkout | Scarica il repository nella CI | 26 dicembre 2026 |

## Aggiungere una voce

La voce si aggiunge nella stessa pull request che introduce il componente, dopo aver verificato:

- la licenza nel sorgente ufficiale della versione usata, non solo nei metadati del pacchetto;
- le condizioni di redistribuzione e gli avvisi di copyright da conservare;
- la provenienza, la manutenzione e le vulnerabilità note;
- le dipendenze transitive;
- per il firmware, le condizioni specifiche del file distribuito.

Un componente con licenza assente, incerta o con obblighi rilevanti richiede l'approvazione del responsabile del progetto prima dell'integrazione.

Con le prime dipendenze Cargo si potrà valutare la generazione automatica dell'inventario e di una distinta dei componenti (SBOM), come previsto dalla REV11.
