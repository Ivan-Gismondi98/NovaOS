# Token del Design System

I token seguono la struttura JSON del Design Tokens Community Group e sono la fonte dei valori per mockup e, in seguito, codice. Il significato è descritto nel [Design System](../NOVA_DESIGN_SYSTEM.md) e nei [temi](../NOVA_THEME_SPECIFICATION.md).

| File | Contenuto |
|---|---|
| `base.tokens.json` | Valori comuni: spazi, raggi, caratteri, movimento |
| `pure.theme.tokens.json` | NOVA Pure |
| `cosmic.theme.tokens.json` | NOVA Cosmic |
| `deep-blue.theme.tokens.json` | NOVA Deep Blue |

Dopo ogni modifica:

```sh
python3 scripts/design/verifica_token.py
```

Il controllo usa solo la libreria standard di Python. Verifica che i temi definiscano gli stessi token, che i riferimenti esistano e che il contrasto rispetti le soglie anche dietro al vetro. Lo stesso controllo è nella CI.

Poi si aggiorna il codice Rust di `nova-theme`, che nasce da questi file:

```sh
python3 scripts/design/genera_tema.py
```

Con `--check` lo script segnala soltanto se il codice non è allineato.
