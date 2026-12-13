# yt-music

Lekki, zero-GPU odtwarzacz YouTube Music w terminalu — napisany w **Rust** (TUI: Ratatui).
Audio odtwarza `mpv` (bez wideo), streamy rozwiązuje `yt-dlp`, sterowanie idzie przez natywne mpv IPC (Unix socket, bez `socat`).

## Instalacja (jedno polecenie)

```bash
curl -fsSL https://raw.githubusercontent.com/KarpiskoJedne/yt-music-cli/main/install.sh | bash
```

Instalator: instaluje brakujące zależności systemowe (`mpv`, `yt-dlp`, `curl`) dla dnf/apt/pacman/zypper/apk/xbps, pobiera źródła, buduje wersję release i instaluje binarię do `~/.local/bin/yt-music`.

### Budowa ze źródeł

```bash
git clone https://github.com/KarpiskoJedne/yt-music-cli.git
cd yt-music-cli
cargo build --release
install -Dm755 target/release/yt-music ~/.local/bin/yt-music
```

## Wymagania

- `mpv`, `yt-dlp`, `curl`
- Rust (do budowy ze źródeł; instalator sam zainstaluje przez rustup, jeśli go brakuje)

## Uruchomienie

```bash
yt-music                  # interfejs TUI
yt-music search daft punk # wyszukaj i wypisz wyniki (bez TUI)
yt-music play daft punk   # odtwórz pierwszy wynik przez mpv
yt-music --help
```

Jeśli jestem zalogowany w przeglądarce, prywatne playlisty (m.in. „Liked Videos”) wymagają ciasteczek — wybierz przeglądarkę w aplikacji klawiszem `b` (zapisywana w konfiguracji) albo ustaw zmienną:

```bash
YT_MUSIC_BROWSER=chrome yt-music
```

## Funkcje

- **Wyszukiwanie** utworów przez `yt-dlp` (`ytsearch20:`), odtwarzanie z listy wyników
- **Kolejka** odtwarzania z nawigacją, usuwaniem (`x`) i skokiem do pozycji
- **Widoki**: Search / Queue / Favorites / Playlists / History (klawisze `1`–`5`, `Tab`)
- **Ulubione** (`f`), **lokalne playlisty** (tworzenie `c`, dodawanie `A`, usuwanie `d`/`D`), **historia** odtwarzania — zapisywane lokalnie
- **Liked Videos** (`L`) i **Twoje playlisty z YouTube** (`P`) — wymagają cookies przeglądarki
- **Sterowanie mpv**: pauza, next/prev, volume, mute, seek ±10 s, shuffle (`S`), repeat off→all→one (`r`)
- **Teksty piosenek** (`l`) — synchroniczne (LRC) z LRCLIB, podświetlanie bieżącej linii i cache na dysku
- **Wybór przeglądarki do cookies** (`b`): Chrome, Chromium, Brave, Edge, Vivaldi, Opera, Firefox, Helium (auto-wykrywanie profilu), „public only”
- **Pasek postępu**, pozycja w kolejce, status mpv odświeżany na żywo

## Skróty klawiaturowe

| Klawisz | Akcja |
|---|---|
| `/` | wyszukaj |
| `↑`/`↓` lub `k`/`j` | poprzedni / następny |
| `PgUp`/`PgDn`, `Home`/`End` | szybkie przewijanie listy |
| `Enter` | odtwórz / otwórz |
| `Space` | pauza / wznowienie (lub odtwórz, gdy nic nie gra) |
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
| `A` | dodaj do playlisty lokalnej (prompt z nazwą) |
| `c` | nowa playlista lokalna (widok Playlists) |
| `d` / `D` | usuń z listy / usuń playlistę |
| `L` / `P` | Liked Videos / Twoje playlisty YouTube |
| `b` | przeglądarka do cookies |
| `l` | tekst piosenki |
| `1`–`5`, `Tab` | przełączanie widoków |
| `?` | pomoc |
| `q` / `Ctrl+C` | wyjście |

## Pliki konfiguracyjne i dane

- `~/.config/yt-music/config.yaml` — przeglądarka, głośność, shuffle, repeat
- `~/.config/yt-music/library.json` — historia, ulubione, playlisty lokalne
- `~/.config/yt-music/lyrics/` — cache tekstów z LRCLIB
- `~/.config/mpv/mpv.conf` — instalator tworzy domyślny tylko, jeśli plik nie istnieje

## Licencja

MIT — zob. [LICENSE](LICENSE).
