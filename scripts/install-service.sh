#!/usr/bin/env bash
set -euo pipefail

echo "=== Instalando OpenDeepCool (GUI + Daemon de Usuário) ==="

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(dirname "$SCRIPT_DIR")"

cd "$PROJECT_DIR"
cargo build --release

mkdir -p "$HOME/.local/bin"
cp target/release/opendeepcool "$HOME/.local/bin/opendeepcool"
chmod +x "$HOME/.local/bin/opendeepcool"

# 1. Regra udev segura (MODE=0660 + TAG+=uaccess: apenas sessao local ativa, sem 0666 global)
echo "Configurando regra udev segura (uaccess, requer sudo)..."
sudo bash -c 'cat << "EOF" > /etc/udev/rules.d/99-opendeepcool.rules
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="3633", MODE="0660", TAG+="uaccess"
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="34d3", ATTRS{idProduct}=="1100", MODE="0660", TAG+="uaccess"
EOF'
sudo udevadm control --reload-rules && sudo udevadm trigger

# 2. Desabilitar servico legado deepcool-digital.service se estiver ativo
if systemctl is-active --quiet deepcool-digital.service 2>/dev/null; then
  echo "Desabilitando servico legado deepcool-digital.service para evitar conflito USB..."
  sudo systemctl disable --now deepcool-digital.service
fi

# 3. Criar servico systemd --user (mantem acesso ao D-Bus MPRIS e PipeWire!)
mkdir -p "$HOME/.config/systemd/user"
cat << EOF > "$HOME/.config/systemd/user/opendeepcool.service"
[Unit]
Description=OpenDeepCool Display Daemon (Telemetry, Music & Animations)
After=graphical-session.target pipewire.service

[Service]
Type=simple
ExecStart=$HOME/.local/bin/opendeepcool --daemon
Restart=always
RestartSec=3s

[Install]
WantedBy=default.target
EOF

systemctl --user daemon-reload
systemctl --user enable --now opendeepcool.service

# 4. Icone SVG e atalho de aplicativo (.desktop casando com o Wayland app_id)
mkdir -p "$HOME/.local/share/icons/hicolor/scalable/apps"
cp "$PROJECT_DIR/assets/opendeepcool.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/io.github.opendeepcool.App.svg"
cp "$PROJECT_DIR/assets/opendeepcool.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/opendeepcool.svg"
gtk-update-icon-cache -f "$HOME/.local/share/icons/hicolor" 2>/dev/null || true

mkdir -p "$HOME/.local/share/applications"
rm -f "$HOME/.local/share/applications/opendeepcool.desktop"
cat << EOF > "$HOME/.local/share/applications/io.github.opendeepcool.App.desktop"
[Desktop Entry]
Name=OpenDeepCool
GenericName=DeepCool Cooler Controller
Comment=Controle DeepCool Digital & LP-Series 14x14 Dot-Matrix
Exec=$HOME/.local/bin/opendeepcool
Icon=$HOME/.local/share/icons/hicolor/scalable/apps/io.github.opendeepcool.App.svg
Terminal=false
Type=Application
Categories=Utility;System;
StartupWMClass=io.github.opendeepcool.App
EOF
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
kbuildsycoca6 --noincremental 2>/dev/null || true

echo "=== OpenDeepCool instalado! ==="
echo "  • Daemon ativo: systemctl --user status opendeepcool.service"
echo "  • Interface GUI: opendeepcool"
