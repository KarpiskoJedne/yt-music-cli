#!/usr/bin/env bash
# yt-music installer — build from GitHub source and install to ~/.local/bin
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive

REPO="KarpiskoJedne/yt-music-cli"
BRANCH="${YT_MUSIC_BRANCH:-main}"
INSTALL_DIR="$HOME/.local/bin"
TARBALL="https://github.com/${REPO}/archive/refs/heads/${BRANCH}.tar.gz"

echo "==> yt-music installer"
echo

# --- system dependencies -------------------------------------------------
missing=()
for cmd in mpv yt-dlp curl; do
  command -v "$cmd" >/dev/null 2>&1 || missing+=("$cmd")
done

if [ "${#missing[@]}" -gt 0 ]; then
  echo "Installing missing system packages: ${missing[*]}"
  if command -v dnf >/dev/null 2>&1; then
    sudo dnf install -y "${missing[@]}"
  elif command -v apt-get >/dev/null 2>&1; then
    sudo apt-get update
    sudo apt-get install -y "${missing[@]}"
  elif command -v pacman >/dev/null 2>&1; then
    sudo pacman -Sy --noconfirm "${missing[@]}"
  elif command -v zypper >/dev/null 2>&1; then
    sudo zypper install -y "${missing[@]}"
  elif command -v apk >/dev/null 2>&1; then
    sudo apk add --no-cache "${missing[@]}"
  elif command -v xbps-install >/dev/null 2>&1; then
    sudo xbps-install -Sy "${missing[@]}"
  else
    echo "Error: no supported package manager found. Install manually: ${missing[*]}" >&2
    exit 1
  fi
fi

# --- build dependencies for the GUI (Wayland/X11 headers) ------------------
if pkg-config --exists xkbcommon wayland-client 2>/dev/null; then
  echo "==> GUI build headers already present, skipping package install."
else
  echo "==> Installing GUI build dependencies (libxkbcommon + wayland headers)..."
  if command -v dnf >/dev/null 2>&1; then
    sudo dnf install -y libxkbcommon-devel wayland-devel
  elif command -v apt-get >/dev/null 2>&1; then
    sudo apt-get install -y libxkbcommon-dev libwayland-dev
  elif command -v pacman >/dev/null 2>&1; then
    sudo pacman -Sy --noconfirm libxkbcommon wayland
  elif command -v zypper >/dev/null 2>&1; then
    sudo zypper install -y libxkbcommon-devel wayland-devel
  elif command -v apk >/dev/null 2>&1; then
    sudo apk add --no-cache libxkbcommon-dev wayland-dev
  elif command -v xbps-install >/dev/null 2>&1; then
    sudo xbps-install -Sy libxkbcommon-devel wayland-devel
  else
    echo "Warning: unknown distro — if the GUI build fails, install libxkbcommon + wayland development headers manually." >&2
  fi
fi

# --- Rust toolchain --------------------------------------------------------
if ! command -v cargo >/dev/null 2>&1; then
  echo "==> Cargo not found — installing Rust via rustup (minimal profile)..."
  mkdir -p "$HOME/.cache"
  tmp_init="$(mktemp -p "$HOME/.cache")"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o "$tmp_init"
  if [ -r /dev/tty ]; then
    bash "$tmp_init" -y --profile minimal </dev/tty
  else
    bash "$tmp_init" -y --profile minimal </dev/null
  fi
  rm -f "$tmp_init"
  export PATH="$HOME/.cargo/bin:$PATH"
fi
command -v cargo >/dev/null 2>&1 || { echo "Error: cargo still not found. Install Rust: https://rustup.rs/" >&2; exit 1; }

# --- download sources, build, install -------------------------------------
# Build under ~/.cache, NOT /tmp (/tmp is often a small tmpfs with a user quota).
mkdir -p "$HOME/.cache/yt-music-build"
workdir="$(mktemp -d -p "$HOME/.cache/yt-music-build")"
trap 'rm -rf "$workdir"' EXIT

echo "==> Downloading ${REPO}@${BRANCH}..."
curl -fsSL "$TARBALL" -o "$workdir/repo.tar.gz"
tar -xzf "$workdir/repo.tar.gz" -C "$workdir"
src_dir="$workdir/yt-music-cli-${BRANCH}"
[ -f "$src_dir/Cargo.toml" ] || { echo "Error: unexpected archive layout in $src_dir" >&2; exit 1; }

echo "==> Building (release)..."
(cd "$src_dir" && cargo build --release)

mkdir -p "$INSTALL_DIR"
install -Dm755 "$src_dir/target/release/yt-music" "$INSTALL_DIR/yt-music"

# --- optional Python venv with ytmusicapi (YouTube playlists/sync) -------
if command -v python3 >/dev/null 2>&1; then
  echo "==> Setting up optional YouTube sync (ytmusicapi in ~/.config/yt-music/venv)..."
  if python3 -m venv "$HOME/.config/yt-music/venv" && "$HOME/.config/yt-music/venv/bin/pip" install -q ytmusicapi; then
    echo "    YouTube playlist creation/sync enabled."
  else
    echo "    Warning: could not set up ytmusicapi venv; YouTube sync will be unavailable (feature is optional)." >&2
  fi
fi

# --- mpv config (only if missing — never clobber user settings) -----------
mkdir -p "$HOME/.config/mpv" "$HOME/.config/yt-music"
if [ ! -f "$HOME/.config/mpv/mpv.conf" ]; then
  cat > "$HOME/.config/mpv/mpv.conf" <<'EOF'
no-video
ytdl-format=bestaudio*/best
cache=yes
demuxer-max-bytes=50M
msg-level=all=fatal,status=status
EOF
  echo "==> Wrote default ~/.config/mpv/mpv.conf"
fi

echo
echo "==> Installed: $INSTALL_DIR/yt-music"
case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *) echo "    Add to PATH: export PATH=\"$INSTALL_DIR:\$PATH\"" ;;
esac
echo "    Run: yt-music"
