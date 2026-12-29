# Componenti delle applicazioni di ArtCraft

Le [applicazioni di ArtCraft](../docs/apps/artcraft.md) non fanno parte di NOVA OS e il repository non le contiene: `cargo nova craft` scarica quella ufficiale e ne prepara un pacchetto, con il testo di tutte le licenze in `licenze.txt`.

| Componente | Licenza (SPDX) | Fonte |
|---|---|---|
| WordCraft 0.22.0 | MIT OR Apache-2.0, con caratteri OFL-1.1 | https://github.com/storytold/wordcraft |

Nome e logo non sono concessi dalla licenza del codice: si distribuisce solo la versione ufficiale, senza modifiche.

## Librerie di Ubuntu 24.04

Copiate dai pacchetti installati sul computer che prepara il pacchetto, senza modifiche. Quasi tutte sono anche nel [motore di NOVA Browser](motore-browser.md#librerie-di-ubuntu-2404), con le stesse versioni e licenze: `libbsd0`, `libc6`, `libdrm2`, `libedit2`, `libexpat1`, `libffi8`, `libgcc-s1`, `libicu74`, `libllvm20`, `liblzma5`, `libmd0`, `libstdc++6`, `libtinfo6`, `libwayland-client0`, `libx11-xcb1`, `libxau6`, `libxcb1` e le sue estensioni, `libxdmcp6`, `libxml2`, `libxshmfence1`, `libzstd1` e `zlib1g`. In più:

| Pacchetto | Versione | Sorgente | Licenza (SPDX) | Uso |
|---|---|---|---|---|
| `mesa-vulkan-drivers` | 25.2.8-0ubuntu0.24.04.5 | `mesa` | MIT | Vulkan eseguito dal processore |
| `libvulkan1` | 1.3.275.0-1build1 | `vulkan-loader` | Apache-2.0 | sceglie chi disegna |
| `libwayland-cursor0` | 1.22.0-2.1build1 | `wayland` | MIT | forma del puntatore |
| `libxkbcommon0` | 1.6.0-1build1 | `libxkbcommon` | MIT | tastiera |
| `xkb-data` | 2.41-2ubuntu1.1 | `xkeyboard-config` | MIT | disposizioni della tastiera |

Nella prima prova `libxml2` era una versione modificata da chi gestisce quel computer. **Prima di pubblicare un pacchetto** va preparato su un Ubuntu ordinario, e vanno offerti i sorgenti delle librerie con licenza LGPL, come per il motore.
