#!/usr/bin/env bash
set -euo pipefail

INSTALL_DIR="$HOME/.local/bin"
CONFIG_DIR="$HOME/.config/yt-music"
REPO_RAW="https://raw.githubusercontent.com/KarpiskoJedne/yt-music-cli/main"

echo "==> yt-music (Rust TUI) installer"
echo ""

# Sprawdź zależności systemowe
missing=()
command -v mpv >/dev/null 2>&1 || missing+=(mpv)
command -v yt-dlp >/dev/null 2>&1 || missing+=(yt-dlp)
command -v socat >/dev/null 2>&1 || missing+=(socat)
command -v curl >/dev/null 2>&1 || missing+=(curl)

if [ "${#missing[@]}" -gt 0 ]; then
  echo "Installing missing system packages: ${missing[*]}"
  if command -v dnf >/dev/null 2>&1; then
    sudo dnf install -y "${missing[@]}"
  elif command -v apt-get >/dev/null 2>&1; then
    sudo apt-get update && sudo apt-get install -y "${missing[@]}"
  elif command -v pacman >/dev/null 2>&1; then
    sudo pacman -Sy --noconfirm "${missing[@]}"
  elif command -v zypper >/dev/null 2>&1; then
    sudo zypper install -y "${missing[@]}"
  elif command -v apk >/dev/null 2>&1; then
    sudo apk add --no-cache "${missing[@]}"
  elif command -v xbps-install >/dev/null 2>&1; then
    sudo xbps-install -Sy "${missing[@]}"
  else
    echo "Please install manually: ${missing[*]}" >&2
    exit 1
  fi
fi

mkdir -p "$INSTALL_DIR" "$CONFIG_DIR"

# Pobierz skompilowaną binarię (jeśli dostępna) lub buduj ze źródeł
if command -v cargo >/dev/null 2>&1; then
  echo "==> Building from source with cargo..."
  tmpdir=$(mktemp -d)
  curl -fsSL "$REPO_RAW/Cargo.toml" -o "$tmpdir/Cargo.toml"
  curl -fsSL "$REPO_RAW/src/main.rs" -o "$tmpdir/main.rs"
  mkdir -p "$tmpdir/src"
  for f in app config events player tui; do
    curl -fsSL "$REPO_RAW/src/$f.rs" -o "$tmpdir/src/$f.rs"
  done
  cd "$tmpdir"
  cargo build --release 2>/dev/null
  cp "$tmpdir/target/release/yt-music" "$INSTALL_DIR/yt-music"
  rm -rf "$tmpdir"
else
  echo "==> Downloading prebuilt binary..."
  curl -fsSL "$REPO_RAW/target/release/yt-music" -o "$INSTALL_DIR/yt-music" 2>/dev/null || {
    echo "Error: cargo not found and no prebuilt binary available. Install Rust first: https://rustup.rs/" >&2
    exit 1
  }
fi

chmod +x "$INSTALL_DIR/yt-music"

# Konfiguracja mpv (audio-only)
cat > "$HOME/.config/mpv/mpv.conf" << 'EOF'
no-video
ytdl-format=bestaudio*/best
cache=yes
demuxer-max-bytes=50M
script-opts=ytdl_hook-ytdl_path=$HOME/.local/bin/yt-dlp
msg-level=all=fatal,status=status
term-playing-msg=\n  ▶ Playing: ${media-title}\n
EOF

echo ""
echo "==> Installed yt-music to $INSTALL_DIR/yt-music"
echo "    Make sure $INSTALL_DIR is in your PATH:"
echo "      export PATH=\"$HOME/.local/bin:\$PATH\""
echo ""
echo "    Run: yt-music"
