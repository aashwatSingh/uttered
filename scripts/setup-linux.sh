#!/usr/bin/env bash
# Installs what is needed to build Uttered from source on Linux.
# Usage: ./scripts/setup-linux.sh
# Rust (https://rustup.rs) and Node.js 22 or newer are not installed by this script.
set -euo pipefail

sudo=""
if [ "$(id -u)" -ne 0 ]; then sudo="sudo"; fi

if command -v apt-get >/dev/null 2>&1; then
  $sudo apt-get update
  $sudo apt-get install -y --no-install-recommends \
    build-essential curl file pkg-config cmake clang libclang-dev patchelf rpm xdg-utils \
    libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev \
    libasound2-dev libxdo-dev libx11-dev libxtst-dev libxi-dev libxkbcommon-dev libxkbcommon-x11-dev \
    libwayland-dev libevdev-dev libudev-dev libdbus-1-dev
elif command -v dnf >/dev/null 2>&1; then
  $sudo dnf install -y \
    gcc gcc-c++ make curl file pkgconf-pkg-config cmake clang clang-devel patchelf rpm-build xdg-utils \
    webkit2gtk4.1-devel gtk3-devel libayatana-appindicator-gtk3-devel librsvg2-devel openssl-devel \
    alsa-lib-devel libxdo-devel libX11-devel libXtst-devel libXi-devel libxkbcommon-devel \
    libxkbcommon-x11-devel wayland-devel libevdev-devel systemd-devel dbus-devel
elif command -v pacman >/dev/null 2>&1; then
  $sudo pacman -S --needed --noconfirm \
    base-devel curl file pkgconf cmake clang patchelf rpm-tools xdg-utils \
    webkit2gtk-4.1 gtk3 libayatana-appindicator librsvg openssl alsa-lib xdotool libx11 libxtst libxi \
    libxkbcommon libxkbcommon-x11 wayland libevdev systemd-libs dbus
else
  echo "This script knows apt, dnf and pacman. Install the Tauri 2 Linux prerequisites,"
  echo "plus the ALSA, XTest, xkbcommon and evdev development packages, with your package manager."
  exit 1
fi

echo "Done. Next: npm ci && npm run tauri build"
