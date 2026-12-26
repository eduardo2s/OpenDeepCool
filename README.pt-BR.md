<p align="center">
  <img src="assets/opendeepcool.svg" width="96" alt="Logo OpenDeepCool" />
</p>

<h1 align="center">OpenDeepCool</h1>

<p align="center">
  <strong>Estúdio desktop nativo em Rust e daemon em segundo plano para coolers DeepCool Digital e LP-Series (Linux & Windows).</strong><br/>
  Telemetria em tempo real, Pixel Studio 14×14 interativo, animações arcade, importador de GIF/PNG, modo combinado Temperatura + Equalizador de Música, System Tray e interface multi-idioma.
</p>

<p align="center">
  <a href="README.md">English</a> · <strong>Português (BR)</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/UI-GTK4-10B981?logo=gtk" alt="GTK4" />
  <img src="https://img.shields.io/badge/Plataforma-Linux%20%7C%20Windows-blue" alt="Linux e Windows" />
  <img src="https://img.shields.io/badge/Licen%C3%A7a-GPL--3.0-green" alt="GPL-3.0" />
</p>

---

## Capturas de Tela

<p align="center">
  <img src="docs/screenshots/pt-br/01_telemetry.png" width="88%" alt="Telemetria e Preview 14x14 ao vivo" />
</p>

<details>
  <summary>Mais capturas de tela (Animações e Velocidade, Multi-Idioma e Sistema)</summary>
  <br/>
  <p align="center">
    <img src="docs/screenshots/pt-br/04_animations.png" width="88%" alt="Animações (Space Invader), Letreiro e Importador de GIF" />
  </p>
  <p align="center">
    <img src="docs/screenshots/pt-br/06_system_i18n.png" width="88%" alt="Sistema, Autostart e Seletor de Idioma" />
  </p>
</details>

---

## Recursos

- **Motor Completo para Matriz LED 14×14 da Série DeepCool LP (`LP240` / `LP360`, USB `3633:000C`):**
  - **Telemetria & Relógio:** Temperatura (°C / °F), uso (%) e consumo (W) de CPU/GPU em linha simples ou dupla, relógio digital (`HH:MM`) e rotação (`0° / 90° / 180° / 270°`).
  - **Modo Combinado Temperatura + Música:** Temperatura de CPU/GPU na metade superior + **equalizador de áudio de 14 bandas** (ou título da música rolando) na metade inferior.
  - **Música & Visualizador de Áudio:**
    - **Linux:** **MPRIS** nativo (D-Bus) + analisador de espectro de 14 bandas sob demanda via PipeWire/PulseAudio.
    - **Windows:** **GSMTC** nativo (Global System Media Transport Controls) + equalizador de 14 bandas via **WASAPI Loopback**.
    - Volta automaticamente para temperatura quando a música pausa.
  - **12 Animações Procedurais & Arcade:** *Space Invader*, *Cobrinha (Snake)*, *Pac-Man*, *Pong*, *Matrix Rain*, *Onda Senoidal*, *Batimento*, *Chamas Pixel*, *Bola Quicando*, *Fan Giratório*, *Radar Sonar* e *Game of Life* — com controle contínuo de velocidade (`0.20×` – `2.50×`).
  - **Pixel Studio 14×14 Interativo:** Clique/arraste esquerdo para desenhar, clique/arraste direito para apagar, indicador de hover, inverter, espelhar, girar 90° e presets prontos sincronizados ao vivo com o watercooler.
  - **Letreiro Rolante & Importador Assíncrono de GIF/Imagem:** Texto rolante com normalização de acentos ou importação de `.gif`, `.png`, `.jpg` e `.webp` (decodificado em thread separada, em streaming e com limite de memória contra *decompression bombs*).
  - **Ciclo Automático:** Alterna entre Telemetria, Relógio, Música, Animação e Pixel Art em intervalo configurável (`5s / 8s / 15s / 30s`).
- **Suporte Multi-Modelo DeepCool (protocolos USB HID `0x3633` fiéis):**
  - **LP240 / LP360** (`0x000C`) — Matriz LED 14×14 completa
  - **AK400 / AK500 / AK620 Digital, SE & Pro**, **AG400 / AG620 Digital**
  - **LS520 / LS720 SE Digital**, **LD240 / LD360**, **LQ240 / LQ360**, **Assassin IV VC Vision**
  - **CH360 / CH510 Mesh Digital / CH560 / CH170 / CH270 / CH690 / Morpheus**
- **Bandeja do Sistema (System Tray), Autostart & Daemon:**
  - Minimiza para a bandeja ao fechar (`ksni` no Linux, `tray-icon` no Windows) com atalhos rápidos de cena e instância única.
  - Opção multiplataforma **Iniciar com o sistema** (`XDG autostart` no Linux; Agendador de Tarefas elevado sem prompt UAC no Windows).
  - Daemon em segundo plano (`opendeepcool --daemon`) com trava exclusiva USB (`File::try_lock`) e hot-reload atômico de `config.toml`.
- **Interface e Bandeja Multi-Idioma (i18n zero-dependência):**
  - Detecção automática do idioma do sistema + troca instantânea: tradução completa em **English**, **Português (BR)** e **Español**, além de traduções parciais extensíveis (com fallback em inglês) para **Deutsch**, **Français**, **简体中文** e **日本語**.

---

## Segurança de Hardware

O OpenDeepCool envia **apenas** pacotes voláteis de 64 bytes para atualização do visor via USB HID (com limite ≤ 15 FPS e *dirty-check*). Ele **nunca** grava em flash/EEPROM do dispositivo, nunca abre PIDs USB desconhecidos e nunca interfere no controle de bomba, PWM ou voltagem dos fans (que continuam sob controle da placa-mãe).

---

## Instalação

### Windows 10 / 11
Baixe a versão mais recente em **GitHub Releases**:
- **`OpenDeepCool-Setup-x86_64.exe`** — Instalador Inno Setup (inclui runtime GTK4 + `PawnIOLib` para leitura precisa de temperatura em Ryzen/Intel + autostart opcional).
- **`OpenDeepCool-windows-x86_64-portable.zip`** — Pacote portátil pronto para uso.

Ou compile a partir do código-fonte no Windows (MSYS2 UCRT64 + Rust + Inno Setup):
```powershell
.\scripts\build-windows.ps1
```

### Linux (Arch / CachyOS / Fedora / Ubuntu)
Pré-requisitos: Rust (`rustc`/`cargo`), `gtk4`, `hidapi`/`libudev` e PipeWire/PulseAudio (`pactl`/`parec`) para o equalizador de áudio opcional.

```bash
git clone https://github.com/eduardo2s/OpenDeepCool.git
cd OpenDeepCool
cargo build --release
./target/release/opendeepcool
```

Instalar binário, regra udev segura (`uaccess`), ícone, autostart e serviço `systemd --user`:
```bash
chmod +x scripts/install-service.sh
./scripts/install-service.sh
```

> **Nota:** Se você tinha o `deepcool-digital-linux` instalado antes, desabilite o serviço legado para evitar disputa pela tela USB:
> ```bash
> sudo systemctl disable --now deepcool-digital.service
> ```

### Flags de Linha de Comando
- `opendeepcool` — Abre a interface desktop (minimiza para a bandeja ao fechar).
- `opendeepcool --tray` — Inicia minimizado direto na bandeja do sistema.
- `opendeepcool --daemon` — Modo daemon em segundo plano lendo `config.toml`.

---

## Licença, Créditos & Inspiração

Licenciado sob **GPL-3.0-or-later** — veja [LICENSE](LICENSE).

- **[Nortank12/deepcool-digital-linux](https://github.com/Nortank12/deepcool-digital-linux)** — O OpenDeepCool nasceu diretamente do uso do `deepcool-digital-linux` no Linux (CachyOS). Todo o mapeamento dos protocolos USB HID da linha DeepCool (LP, AK, AG, LS, LD, LQ, CH e CH510) foi adaptado do trabalho incrível em GPL-3.0 do Nortank12.
- **OpenLogi** — Inspiração de UX para uma interface desktop nativa em Rust rápida, com preview ao vivo do hardware e integração com a bandeja do sistema.
- **[PawnIO](https://pawnio.eu/)** — Módulos assinados de leitura de sensores usados no Windows para telemetria precisa de CPUs AMD Ryzen e Intel (veja [assets/pawnio/LICENSE-PawnIO.Modules.txt](assets/pawnio/LICENSE-PawnIO.Modules.txt)).
