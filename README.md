# yt-music

Lightweight, zero-GPU terminal YouTube Music player written in **Rust** with a [Ratatui](https://github.com/ratatui/ratatui) TUI.

Plays audio via `mpv` (no video window), resolves streams with `yt-dlp`, and controls playback through `mpv` JSON IPC.

## Features

- **Rust TUI** — keyboard-driven terminal interface (Ratatui + crossterm)
- **Zero-GPU audio** — `mpv --no-video`, no window overhead
- **Search & play** — search YouTube Music tracks from the terminal
- **Playback controls** — pause, next, prev, volume up/down, mute, stop
- **Config persistence** — settings saved to `~/.config/yt-music/config.yaml`
- **Cross-distro** — auto-installs `mpv`, `yt-dlp`, `socat`, `curl`

## Requirements

- `mpv` — audio player
- `yt-dlp` — stream resolver
- `socat` — IPC messaging to mpv
- `curl` — downloader

## Install

One-liner:

```bash
curl -fsSL https://raw.githubusercontent.com/KarpiskoJedne/yt-music-cli/main/install.sh | bash
```

Or clone and build:

```bash
git clone https://github.com/KarpiskoJedne/yt-music-cli.git
cd yt-music-cli
cargo build --release
cp target/release/yt-music ~/.local/bin/
export PATH="$HOME/.local/bin:$PATH"
```

## Usage

```bash
yt-music
```

### Controls

| Key | Action |
|-----|--------|
| `/` | Search track |
| `Space` | Pause / resume |
| `n` | Next track |
| `p` | Previous track |
| `+` | Volume up |
| `-` | Volume down |
| `m` | Mute / unmute |
| `s` | Stop playback |
| `q` | Quit |

## Configuration

Settings are saved in `~/.config/yt-music/config.yaml`:

```yaml
browser: null
volume: 100
download_dir: ~/Music/yt-music
```

## License

MIT License
