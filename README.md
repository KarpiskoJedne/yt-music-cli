# yt-music

Lekki odtwarzacz YouTube Music — nowoczesne **GUI w Rust** (egui/eframe) jako interfejs domyślny, plus pełny interfejs terminalowy (TUI, Ratatui).
Audio odtwarza `mpv` (bez wideo, zero GPU na wideo), streamy rozwiązuje `yt-dlp`, sterowanie idzie przez natywne mpv IPC (Unix socket, bez `socat`).

## Instalacja (jedno polecenie)

```bash
curl -fsSL https://raw.githubusercontent.com/KarpiskoJedne/yt-music-cli/main/install.sh | bash
```

Instalator: instaluje zależności (`mpv`, `yt-dlp`, `curl` oraz nagłówki GUI `libxkbcommon`/`wayland`) dla dnf/apt/pacman/zypper/apk/xbps, pobiera źródła, buduje wersję release i instaluje binarię do `~/.local/bin/yt-music`.

### Budowa ze źródeł

Wymagane pakiety deweloperskie GUI (Fedora): `sudo dnf install libxkbcommon-devel wayland-devel`

```bash
git clone https://github.com/KarpiskoJedne/yt-music-cli.git
cd yt-music-cli
cargo build --release
install -Dm755 target/release/yt-music ~/.local/bin/yt-music
```

Wersja bez GUI (tylko TUI):

```bash
cargo build --release --no-default-features
```

## Wymagania

- `mpv`, `yt-dlp`, `curl`
- Rust (do budowy; instalator sam zainstaluje przez rustup, jeśli go brakuje)

## Uruchomienie

```bash
yt-music                  # GUI (bez wyświetlacza automatycznie spada do TUI)
yt-music gui              # GUI
yt-music tui              # interfejs terminalowy (TUI)
yt-music search daft punk # wyszukaj i wypisz wyniki (bez GUI/TUI)
yt-music play daft punk   # odtwórz pierwszy wynik przez mpv
yt-music --help
```

## Ciasteczka przeglądarki (automatycznie, za zgodą)

Przy pierwszym uruchomieniu GUI automatycznie wykrywa zainstalowane przeglądarki (Chrome, Chromium, Brave, Edge, Vivaldi, Opera, Firefox, Helium) i pokazuje kartę zgody:

- **„Allow … cookies”** — zapisuje wybór raz i używa ciasteczek automatycznie (yt-dlp czyta je lokalnie z profilu przeglądarki) do Liked Videos i prywatnych playlist
- **„Continue without cookies”** — tryb publiczny; decyzję można zmienić w **Settings** (przycisk w sidebarze)

Zmianę przeglądarki znajdziesz też w Settings (lista wykrytych profili + „Refresh detected browsers”). Bez GUI nadpisujesz wybór zmienną:

```bash
YT_MUSIC_BROWSER=chrome yt-music
```

> Uwaga: przed wczytaniem prywatnych playlist zamknij wybraną przeglądarkę — Chromium-y blokują bazę cookies, gdy są uruchomione.

## Funkcje

### GUI (domyślne)

- Ciemny, nowoczesny interfejs: sidebar z nawigacją (Search / Queue / Favorites / Playlists / History), górny pasek wyszukiwania, karty utworów z przyciskami akcji
- Dolny pasek odtwarzacza: tytuł, play/pause, next/prev, shuffle, repeat (off/all/one), suwak pozycji (seek), głośność, przełącznik tekstów
- Panel **tekstów piosenek** (`Lyrics`) — synchroniczne LRC z LRCLIB, podświetlenie bieżącej linii, autoscroll, cache na dysku
- Okna: **Settings** (cookies przeglądarki, shuffle, repeat), **Help**, tworzenie playlisty, dodawanie utworu do playlisty
- Skróty: `Space` pauza, `N`/`P` następny/poprzedni, `L` teksty, `F` ulubione

### Wspólne (GUI + TUI)

- **Wyszukiwanie** przez `yt-dlp` (`ytsearch20:`), odtwarzanie z listy wyników
- **Kolejka** odtwarzania, **ulubione**, **lokalne playlisty**, **historia** — zapisywane lokalnie
- **Liked Videos** i **Twoje playlisty z YouTube** (wymagają cookies przeglądarki)
- **Sterowanie mpv**: pauza, next/prev, volume, mute, seek ±10 s, shuffle, repeat
- **Wybór przeglądarki do cookies** z auto-wykrywaniem profili

### Skróty TUI

| Klawisz | Akcja |
|---|---|
| `/` | wyszukaj |
| `↑`/`↓` lub `k`/`j` | poprzedni / następny |
| `Enter` | odtwórz / otwórz |
| `Space` | pauza / wznowienie |
| `n` / `p` | następny / poprzedni utwór |
| `+` / `-` | głośność |
| `m` | wyciszenie |
| `<`/`>` lub `←`/`→` | −10 s / +10 s |
| `s` | stop |
| `S` | shuffle wł/wył |
| `r` | repeat: off → all → one |
| `a` | dodaj do kolejki |
| `x` | usuń z kolejki (widok Queue) |
| `f` | ulubione wł/wył |
| `A` | dodaj do playlisty lokalnej |
| `c` | nowa playlista lokalna (widok Playlists) |
| `d` / `D` | usuń z listy / usuń playlistę |
| `L` / `P` | Liked Videos / Twoje playlisty YouTube |
| `b` | przeglądarka do cookies |
| `l` | tekst piosenki |
| `1`–`5`, `Tab` | przełączanie widoków |
| `?` | pomoc |
| `q` / `Ctrl+C` | wyjście |

## Pliki konfiguracyjne i dane

- `~/.config/yt-music/config.yaml` — przeglądarka, `cookies_decided` (zgoda), głośność, shuffle, repeat
- `~/.config/yt-music/library.json` — historia, ulubione, playlisty lokalne
- `~/.config/yt-music/lyrics/` — cache tekstów z LRCLIB
- `~/.config/mpv/mpv.conf` — instalator tworzy domyślny tylko, jeśli plik nie istnieje

## Licencja

MIT — zob. [LICENSE](LICENSE).
