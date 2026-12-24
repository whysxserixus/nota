<div align="center">

# Nota

**Desktop YouTube Music player with word-synced lyrics, your own queue and Material 3 Expressive design.**

[![CI](https://img.shields.io/github/actions/workflow/status/whysxserixus/nota/build.yml?branch=master&style=flat-square&label=CI&labelColor=0d0d10&logo=githubactions&logoColor=white)](https://github.com/whysxserixus/nota/actions/workflows/build.yml) [![Release](https://img.shields.io/github/v/release/whysxserixus/nota?style=flat-square&label=release&labelColor=0d0d10&color=7a4dff)](https://github.com/whysxserixus/nota/releases/latest) [![Downloads](https://img.shields.io/github/downloads/whysxserixus/nota/total?style=flat-square&label=downloads&labelColor=0d0d10&color=4d71ff)](https://github.com/whysxserixus/nota/releases) [![Platforms](https://img.shields.io/badge/platforms-Windows%20·%20Android-2ec4b6?style=flat-square&labelColor=0d0d10)](https://github.com/whysxserixus/nota/releases/latest) [![Telegram](https://img.shields.io/badge/bug%20reports-@rayde1__bot-26a5e4?style=flat-square&labelColor=0d0d10&logo=telegram&logoColor=white)](https://t.me/rayde1_bot) [![License](https://img.shields.io/badge/license-MIT-534dff?style=flat-square&labelColor=0d0d10)](./LICENSE)

[Priorities](#priorities) • [Features](#features) • [Architecture](#architecture) • [Getting Started](#getting-started) • [Building](#building) • [Configuration](#configuration) • [Docs](#docs) • [Support](#support) • [License](#license)

</div>

---

> [!NOTE]
> Nota is an unofficial client. Playback goes through the official YouTube Music web player running in a hidden window, signed in to your own Google account – library features need a YouTube Music account, and Premium works as usual. Nota is not affiliated with Google or YouTube.

Rust + Tauri 2 on the desktop, a native Jetpack Compose app on Android. The interface is available in English, Ukrainian (Українська) and Russian (Русский) and follows the system language by default; other system languages fall back to English.

---

<div align="center">

<img src="docs/screenshots/now-playing.webp" width="100%" alt="Now playing: cover, lyrics highlighted word by word and the queue" />

<table>
<tr>
<td width="50%"><img src="docs/screenshots/home.webp" alt="Home with moods, Quick picks and personal mixes" /></td>
<td width="50%"><img src="docs/screenshots/playlist-menu.webp" alt="Playlist with the right-click menu of a song open" /></td>
</tr>
<tr>
<td width="50%"><img src="docs/screenshots/equalizer.webp" alt="Equalizer with presets, live spectrum and sound effects" /></td>
<td width="50%" align="center"><img src="docs/screenshots/mini-player.webp" alt="Mini player with the current lyric line" /></td>
</tr>
</table>

<img src="docs/screenshots/android.webp" width="280" alt="Android app: Now playing with lyrics" />

</div>

---

## Priorities

- **Lyrics first.** Word-by-word timing from BetterLyrics, then YouTube Music and LRCLIB line-synced lyrics, with a per-track offset, translation under every line and a full-screen lyrics mode.
- **Songs, not music videos.** When a track is a music video, Nota plays the audio version of the same song instead – no intros, skits or pauses between verses.
- **Your queue, no surprises.** The queue lives in Nota, and YouTube's own autoplay is kept empty, so the next track is always the one you queued.
- **Native-feeling design.** Material 3 Expressive with dynamic color taken from the cover art, a wavy progress bar, shape morphing and an adaptive layout from phone width to wide screens.
- **Light in the background.** Playback and queue keep working with every window hidden in the tray; the engine plays audio only and never renders video.
- **Privacy.** Listening stats stay on your PC, there is no telemetry, and Nota talks only to the services you enable.
- **The phone is a first-class companion.** Any phone browser becomes a remote via a QR code, and the Android app plays on its own or controls the PC.

---

## Features

- **Lyrics** – word-synced when available, source shown under the text, optional translation, timing offset, full-screen mode (F11) with a blurred cover background.
- **Queue** – play next, add to queue, drag to reorder, shuffle, repeat, save as playlist, one-click undo after the queue was replaced or cleared; radio continues with similar tracks when the queue runs out and skips what you heard in the last few hours.
- **Home** – YouTube Music shelves and moods, Quick picks, new releases from your most played artists and mixes built from your own history ("Mix of the day", "Discover", "Haven't heard in a while").
- **Search** – songs, artists, albums and playlists; moods and genres while the query is empty; recent searches, not recorded in private mode.
- **Animated cover** (off by default) – on the Now playing screen the cover slowly moves and catches the light. It animates the still cover, it is not an artist clip: YouTube Music does not provide those.
- **Library** – playlists, liked songs, albums, artists, subscriptions, history; like / dislike, add to playlist, save albums and playlists.
- **Playlist import** – bring a playlist into YouTube Music from a CSV file (Exportify or any table with title and artist) or from your own Spotify playlists and liked songs. Nota finds each song, shows what is certain, doubtful or missing, and creates a private playlist only after you confirm.
- **Spotify mode** (experimental, optional, at your own risk – [read this first](#spotify-mode)) – switch the whole app to Spotify and back; the two services never run together, and each keeps its own queue, track and page. Playback uses the official Web Playback SDK and needs Spotify Premium; without it you can browse, and Play opens the track in the Spotify app. Lyrics, likes, playlists, listening stats and Last.fm work as in YouTube Music mode, with history kept apart. A CSV playlist can be imported into Spotify too. Radio, mixes and similar artists are worked out from public playlists that contain the artist; Spotify has no dislikes, so Nota keeps its own list. Spotify's audio is protected, so there is no equalizer, effects or spectrum, and tracks fade out and in instead of overlapping. Listen along works across both services.
- **Local files** (PC) – add folders with MP3, M4A/AAC, FLAC, OGG/Opus and WAV; they are played by the same queue, mixed with YouTube Music tracks, with the same equalizer, effects, volume and lyrics (text from the tags or an `.lrc` next to the file first, then LRCLIB).
- **Mini player** on top of other windows, **global hotkeys**, media keys, ⏮ ⏯ ⏭ buttons and track progress on the Windows taskbar icon.
- **Built-in updates**: Nota checks GitHub Releases at startup and every 6 hours, and installs a new version with one click (it downloads the release, replaces `Nota.exe` and restarts; a `Nota-mobile.apk` next to it is updated too).
- **Sound** – natural (cubic) volume curve, crossfade, volume levelling and an equalizer.
- **Sleep timer** – pause after a set time or at the end of the track, with a fade; also from the phone remote.
- **Discord Rich Presence** with an optional current lyric line; **Last.fm** "now playing" and scrobbling; **private mode** turns both off.
- **Local stats** – minutes, plays, top artists and tracks, monthly / yearly summaries with a shareable story image.
- **Phone remote** in the browser and **party mode** – guests on the same Wi-Fi add tracks to the queue by scanning a QR code.
- **Listen along** – share a link and friends with Nota hear the same track at the same second (pause and seek follow you), each from their own YouTube Music or Spotify; a "Listen along" button appears in your Discord status, and people without Nota land on the download page. Free: a tiny Cloudflare relay, no accounts.
- **Right-click menu** – play next, add to queue or a playlist, radio, go to the album or artist and more for songs, albums, playlists and artists; also the Menu key and Shift+F10.
- **Android app** – background playback, lock screen controls, widget, offline downloads (YouTube Music Premium), a menu for every song, offline lyrics cache, "Where to play" switching between phone and PC.
- **Session restore**, start with Windows, tray, remembered window position and monitor, single instance.

---

## Architecture

```
nota/
├── src/
│   ├── main.rs              # Shared state and startup: plugins, command list, setup
│   ├── player.rs            # Playback: now playing, track changes, session, listening stats, Last.fm, lyrics
│   ├── engine.rs            # Engine bridge: RPC to the YouTube Music page, its callbacks, reload watchdog, sleep
│   ├── service.rs           # The active service (YouTube Music or Spotify): switching, one queue per service
│   ├── commands.rs          # UI commands and remote_invoke (the same commands from the phone)
│   ├── windows.rs           # Windows, monitors, tray, global hotkeys
│   ├── page.rs              # Unloads the main window's page while it stays hidden
│   ├── playback.rs          # Queue: order, shuffle, repeat, radio
│   ├── local.rs             # Local files: folders, scan, tags, the protocol that serves indexed files, the player window
│   ├── local_player.js      # Replaces engine_api.js in that window: inject.js controls a plain <video> instead of the site's player
│   ├── timer.rs             # Sleep timer
│   ├── inject.js            # Engine script inside music.youtube.com: player control, end of track, Web Audio
│   ├── engine_api.js        # YouTube Music internal API → plain track/album/playlist/artist objects
│   ├── lyrics.rs            # Lyrics sources (BetterLyrics, YouTube Music, LRCLIB) and parsing
│   ├── remote.rs            # Phone remote and party mode: HTTP + SSE server for the local network
│   ├── i18n.rs              # Translations of tray, taskbar, Discord and error texts
│   ├── stats.rs             # Local listening stats
│   ├── discord.rs           # Discord Rich Presence
│   ├── lastfm.rs            # Last.fm now playing and scrobbling
│   ├── taskbar.rs           # Taskbar thumbnail buttons and progress
│   ├── media.rs             # Media keys (Windows SMTC) while the engine sleeps
│   ├── session.rs           # Queue, track and position between launches
│   ├── placement.rs         # Window position and monitor choice
│   ├── config.rs            # config.json
│   ├── files.rs             # Atomic writes, damaged files set aside as *.bad
│   └── logs.rs              # nota.log
├── ui/
│   ├── index.html           # Main window markup; scripts load in order:
│   ├── core.js              #   helpers, state, play/queue actions, likes, playlists
│   ├── components.js        #   track rows, cards, stats widgets
│   ├── views.js             #   navigation and pages
│   ├── moods.js             #   search history, moods and genres on the empty search page
│   ├── local.js             #   "Local files" page
│   ├── player.js            #   sidebar, account, player bar, queue
│   ├── now.js               #   track stats, lyrics, Now playing, frame loop
│   ├── controls.js          #   search, player buttons, remote and pairing dialogs
│   ├── settings.js          #   settings, party, privacy, Last.fm
│   ├── sleep.js             #   sleep timer dialog
│   ├── rest.js              #   restores the place after the page was unloaded
│   ├── app.js               #   progress/volume, shortcuts, Rust events, startup
│   ├── app.css, tokens.css  # Material 3 Expressive styles and tokens
│   ├── theme.js             # Dynamic color from the cover art
│   ├── i18n.js              # UI translations (en, uk, ru)
│   ├── mini.*               # Mini player
│   ├── remote.js            # Phone browser: Tauri calls → remote HTTP API
│   ├── party.*              # Party guest page
│   └── fonts/               # Roboto Flex
├── android/standalone/      # Android app: Jetpack Compose UI + GeckoView engine
├── capabilities/            # Per-window permissions; the YouTube Music page gets only a few commands
├── build.rs                 # Command list for Tauri permissions
└── Cargo.toml
```

<details>
<summary><b>How playback works</b></summary>

- **Engine window.** A hidden Tauri window loads music.youtube.com with `src/inject.js`. It controls the site's own player and reports its state; data requests go through the site's internal API (`src/engine_api.js`).
- **Own queue.** While Nota plays, the engine keeps the site's queue empty and its autoplay off, so the site has nothing to play after a track ends; Nota then starts the next track from its own queue in Rust. A fallback guard mutes and pauses any foreign track if the site's internals change.
- **End of track.** The site's gapless prefetch makes the reported duration grow, so Nota takes the real duration from the seekable range, capped by the video length. A track that does not start within 12 s (ads not counted) is treated as unavailable.
- **Audio instead of music videos.** Before playing, Nota checks the video type. A music video is replaced with its song counterpart or, failing that, with a matching song from search (same title and artist, not much longer than the video).
- **Audio only.** The desktop engine disables the video track; volume, crossfade, levelling and EQ run on Web Audio inside the engine page.
- **Local files.** They play in a separate hidden window that is opened when needed; the YouTube Music page has no access to them. The window gets a file by an id from the index, never by a path, and neither paths nor file ids are sent to any online service. YouTube Music and "Listen along" learn nothing about these tracks; the title and artist are used only for LRCLIB lyrics, the Discord status and Last.fm scrobbling when those are on.
- **Light in the background.** Hiding a window to the tray also hides its page, so the interface draws nothing there (with `unload_page` on, the main page is also unloaded after 5 minutes in the tray and comes back in the same place). The hidden engine page skips covers, fonts and telemetry (never audio, play history, sign-in checks or ads). After 15 minutes on pause with every window hidden, the engine page is unloaded; playing anything, a data request, the phone remote or opening Nota loads it again and continues from the same spot, and media keys keep working meanwhile.
- **Android.** The same `engine_api.js` and `inject.js` run in GeckoView (the Firefox engine), because Google does not allow signing in from the Android WebView.

</details>

---

## Getting Started

### Download

Grab the latest build from [Releases](https://github.com/whysxserixus/nota/releases/latest):

- `Nota-<version>-windows.zip` – unpack anywhere and run `Nota.exe`; keep `WebView2Loader.dll` in the same folder.
- `Nota-mobile.apk` – the Android app.

### Requirements

- Windows 10 or 11, 64-bit, with the Microsoft Edge [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) (preinstalled on Windows 11 and current Windows 10).
- A YouTube Music account. Without Premium the site plays its usual ads; Nota does not touch them.
- Android 8.0 or newer for the Android app.

### First run

1. Start `Nota.exe` and click **Sign in** at the bottom left (or **YouTube Music window** in the tray menu). The window hides itself once you are signed in.
2. Closing the main window hides Nota to the tray; music keeps playing. Quit from the tray menu.
3. The gear next to the search bar opens the settings: language, start with Windows, resume, Discord, Last.fm, crossfade, levelling and equalizer. The monitor choice shows up only when more than one monitor is connected.

### Hotkeys

| Action | Keys |
| --- | --- |
| Play / pause | `Ctrl+Alt+P` (global), `Space` |
| Next / previous track | `Ctrl+Alt+→` / `Ctrl+Alt+←` (global) |
| Mini player | `Ctrl+Alt+M` (global) |
| Show main window | `Ctrl+Alt+N` (global) |
| Search | `Ctrl+K` |
| Full-screen lyrics | `F11`, exit with `F11` or `Esc` |
| Back / forward | Mouse buttons 4 / 5 |

Media keys work too. In lists, double-click a track or click its cover to play it; clicking a song card starts a radio from that song.

### Phone

**Browser remote.** Click the phone button next to the search bar and scan the QR code with a phone on the same Wi-Fi. The phone gets the same interface in a compact layout; playback stays on the PC. Windows may ask to allow Nota through the firewall – allow it for **private** networks. Without a device key the server serves and executes nothing. The same dialog lists the paired devices – **Disconnect** revokes one key, **Disconnect all** revokes every key. If the PC has several network addresses (Ethernet, Wi-Fi, VPN), pick the one in the phone's network under the QR code.

**Android app.** Install `Nota-mobile.apk` (allow installs from that source). It plays music by itself, and **Where to play** finds Nota on the PC in the same Wi-Fi without a QR code – the first connection shows the same 4-digit code on the phone and the PC, and you approve it on the PC; after that switching is one tap and what was playing moves along. In PC mode the phone's volume buttons control the PC, even with the screen off. Nota on the PC also serves the `Nota-mobile.apk` lying next to `Nota.exe`, so the app can update itself from the PC. On aggressive battery savers (MIUI, One UI and others) use **Background work** in the app's settings.

**Downloads on Android.** With YouTube Music Premium you can keep songs, albums, playlists and all your liked songs on the phone and play them without internet. Choose **Download** in a song's menu or on an album or playlist page; everything saved is in the **Downloads** tab, which opens by itself when you start Nota offline. Downloads use YouTube Music's own offline feature, so some songs cannot be saved, and the copies stay valid for about 30 days: open Nota with internet at least once a month to renew them. By default it downloads over Wi-Fi only.

**Song menu on Android.** Three dots or a long press on any song, album or playlist: play next, add to the queue or a playlist, download, radio, album, artist, share.

---

## Building

### Windows

1. Install Rust with [rustup](https://rustup.rs).
2. Build:
   ```bash
   cargo build --release
   ```
3. The result is `target/release/nota.exe`. Tests: `cargo test`.

Both toolchains work:

- **MSVC** (`x86_64-pc-windows-msvc`, the rustup default) – needs Visual Studio Build Tools with the C++ workload and Windows SDK. The exe is self-contained. CI uses this one.
- **GNU** (`x86_64-pc-windows-gnu`) – needs MinGW-w64 (`gcc`, `windres`, e.g. from [WinLibs](https://winlibs.com)) on `PATH`. A GNU build needs `WebView2Loader.dll` next to the exe. The linker warning `.rsrc merge failure: multiple non-default manifests` is harmless.

### Android

Requires JDK 17+, the Android SDK (`ANDROID_HOME` or `android/local.properties`) and Gradle 9.6+.

```bash
cd android
gradle :standalone:assembleRelease
```

The APK lands in `android/standalone/build/outputs/apk/release/standalone-release.apk`. Copy it next to `Nota.exe` as `Nota-mobile.apk` so the PC app can serve it to phones.

`gradle :standalone:testDebugUnitTest` renders the Compose screens with Robolectric + Roborazzi into `android/standalone/build/shots/` – no phone needed.

### Releases

Pushing a `v*` tag runs `.github/workflows/release.yml`: it builds the Windows zip (`Nota.exe` + `WebView2Loader.dll`) and `Nota-mobile.apk` and publishes them as a GitHub release. The release notes are the matching `**vX.Y.Z**` block from the [Changelog](#changelog), so add it (and bump `version` in `Cargo.toml` and `versionName` / `versionCode` in `android/standalone/build.gradle.kts`) before tagging:

```bash
git tag v0.6.0
git push origin v0.6.0
```

The APK is signed with the key from the `ANDROID_DEBUG_KEYSTORE` secret (base64 of a `debug.keystore`), so CI builds install over local ones. Without the secret CI signs with a throwaway key.

---

## Configuration

Settings live in `%APPDATA%\com.nota.player\config.json` (created on first start; restart Nota after editing by hand). Next to it: `history.jsonl` (listening log for stats), `session.json` (saved queue and position), `local.json` (local folders and the tag index) and `window.json` (window placement) – delete any of them to reset that part.

```json
{
  "language": "",
  "check_updates": true,
  "discord_client_id": "",
  "discord_enabled": true,
  "discord_lyrics": true,
  "private_mode": false,
  "autoplay_radio": true,
  "skip_disliked": false,
  "volume": 100,
  "shuffle": false,
  "repeat": "off",
  "mini_always_on_top": true,
  "mini_monitor": "same",
  "mini_hides_main": false,
  "cover_motion": false,
  "user_agent": "",
  "hotkeys": {
    "play_pause": "Ctrl+Alt+P",
    "next": "Ctrl+Alt+Right",
    "previous": "Ctrl+Alt+Left",
    "mini_player": "Ctrl+Alt+M",
    "show_window": "Ctrl+Alt+N"
  },
  "remote_port": 7710,
  "remote_devices": [],
  "resume": "paused",
  "window_monitor": "",
  "compressor": false,
  "eq": "off",
  "eq_bands": [0, 0, 0, 0, 0, 0],
  "eq_presets": [],
  "effect": "none",
  "crossfade": 3,
  "listen_relay": "",
  "listen_name": "",
  "listen_auto_host": true
}
```

| Key | Meaning |
| --- | --- |
| `language` | `""` – follow the system, or `en`, `uk`, `ru`. Unsupported system languages fall back to English. |
| `check_updates` | Look for new releases on GitHub; `false` – never. |
| `discord_client_id` | Optional: your own Discord Application ID, if you want a different app name in your status. Empty – the built-in "Nota" app. |
| `discord_enabled`, `discord_lyrics` | Discord status on / off and whether it shows the current lyric line. |
| `private_mode` | No Discord status and no Last.fm while `true`. |
| `autoplay_radio` | Add similar tracks when the queue ends. |
| `skip_disliked` | Skip tracks you disliked when the next one starts on its own, at most 5 in a row. |
| `volume`, `shuffle`, `repeat` | Updated by Nota itself. |
| `mini_always_on_top` | Keep the mini player above other windows. |
| `mini_monitor` | Monitor for the mini player: `same` – the one with the main window (or where it was last, if hidden), `""` – where the mini player was last, or a monitor name like `\\.\DISPLAY2`. |
| `mini_hides_main` | Hide the main window while the mini player is open; it comes back when the mini player closes. |
| `cover_motion` | Animate the cover on the Now playing screen (30 fps, only while it is visible and playing; has no effect when Windows animations are off). |
| `user_agent` | Custom User-Agent for the YouTube Music window – a fallback if Google refuses the sign-in, e.g. a regular Firefox User-Agent. |
| `hotkeys` | Global hotkeys; an empty string disables one. |
| `remote_port` | Phone remote port; `0` disables the remote. |
| `remote_devices` | Paired remotes: `id`, `name`, SHA-256 `hash` of the device key, `added` (Unix time). Managed from the remote dialog; delete an entry to revoke that device. A `remote_token` from older versions becomes one "paired earlier" device on first start. |
| `resume` | `paused` – restore and stay paused, `play` – continue playing, `off` – start empty. |
| `window_monitor` | Monitor for the main window, e.g. `\\.\DISPLAY2`; empty – where it was closed. |
| `compressor` | Volume levelling. |
| `eq` | Equalizer preset: `off`, `bass`, `vocal`, `rock`, `electronic`, `hiphop`, `pop`, `treble`, `night`, `custom` (uses `eq_bands`) or `my:<name>` from `eq_presets`. |
| `eq_bands` | Gains of the custom equalizer in dB, −12 to 12: 60 Hz, 170 Hz, 500 Hz, 1.5 kHz, 5 kHz, 12 kHz. |
| `eq_presets` | Your own presets: `name` and `bands`. Managed from the settings. |
| `effect` | Sound effect: `none`, `underwater`, `hall`, `orbit`, `phone`. |
| `crossfade` | Crossfade in seconds, 0–8 (`0` – off). |
| `listen_relay` | Listen along relay URL (`https://…`); empty – the built-in one. Use it for a self-hosted copy of `relay/`. |
| `unload_page` | Unload the main window's page after 5 minutes in the tray to save a little memory (about 20 MB while playing). It stays loaded while a dialog, typed text or a playlist import is open. Off by default (`false`). |
| `service` | The active service: `youtube` (default) or `spotify`. |
| `discord_spotify` | Nota's own Discord status in Spotify mode (off by default). |
| `spotify_client_id` | Client ID of your own app in the [Spotify Dashboard](https://developer.spotify.com/dashboard) for Spotify mode and playlist import (not a secret). Redirect URI: `http://127.0.0.1:8898/callback`. Spotify requires the app's owner to have Premium; CSV import needs none of this. |
| `listen_name` | Your name in guests' "Listening along with …"; empty – your Windows user name. |
| `listen_auto_host` | Open a Listen along room by itself as soon as music plays (so the Discord status always has "Listen along"); closes it after 10 minutes without music. On by default (`true`). Also a switch in the Listen along dialog. |

---

## Docs

### Discord status

Works out of the box: Nota uses its built-in Discord application "Nota", so the settings toggle is all you need. "Display current activity" must be on in Discord. Nota's own texts on the card follow its language (Ukrainian, English, Russian); buttons you configure stay as written. The status has a "Listen on YouTube Music" button that opens the current track. While you host **Listen along**, a "Listen along" button comes first and the second slot goes to your first `discord_buttons` entry (or the YouTube Music button) – Discord shows at most two buttons. Discord's own "Join" party button needs party secrets, which Discord does not allow together with buttons, so Nota doesn't use it. While someone listens with you, the line under the cover starts with "Listening together: 2" (a guest's card: "Listening along with …"). A name appears there only if its owner typed it in the Listen along dialog (`listen_name`); the Windows user name never does.

Want a different app name in your status? Create an application at <https://discord.com/developers/applications>, put its **Application ID** into `discord_client_id` and restart Nota.

If friends don't see your status, check **User Settings → Activity Privacy → Share my activity**, the per-server activity privacy setting, and that you are not **Invisible**.

### Command line

While Nota runs, a second launch with one of these arguments controls it – handy for shortcuts, Stream Deck or scripts:

| Command | What it does |
| --- | --- |
| `Nota.exe --toggle` | Play or pause. |
| `Nota.exe --next`, `Nota.exe --previous` | Next or previous track. |
| `Nota.exe --show` | Show the window. |

The first three don't open the window. Exactly one argument is accepted; anything else just shows the window. If Nota isn't running, it starts as usual and the command is ignored.

### Listen along

The top-bar headphones button → **Start** creates a room on a small relay (Cloudflare Worker + Durable Object, source in [`relay/`](relay/README.md)) and copies a link `https://nota-listen.notaplayer.workers.dev/listen#<code>` – the relay serves that page itself. The page tries `nota://listen/<code>`; if Nota doesn't open within ~2 s it offers the download. Nota registers the `nota://` scheme for the current user (`HKCU\Software\Classes\nota`) on every start, as long as its file is named `Nota.exe`, so the portable exe works too; a link opened while Nota runs is handed to the running copy.

While you host, the headphones button stays highlighted and shows the number of listeners as a badge (a toast tells you when someone joins); **Copy link** and **End** live in its dialog. As a guest you get a small "Listening along with …" chip above the player bar with a disconnect button; if the host shows the room in their own Discord status, yours gets a "Listen along" button into the same room.

**Open a room automatically** (on by default, switch in the same dialog, `listen_auto_host`): Nota opens a room as soon as music starts playing, so the Discord status always carries "Listen along" (it shows up about a second after the track starts), and closes it after 10 minutes without music or when private mode is turned on. A guest never becomes a host. If you press **End** yourself, Nota doesn't reopen a room until a new listening session (music again after at least 2 minutes of silence), a restart, **Open now** in the dialog or until you switch the setting off and on. If the relay refuses, Nota tries again after 10 s, 30 s, 1, 2 and then every 5 minutes. When the Discord status has no button, the dialog says why and offers to fix it; `nota.log` notes each change.

**Across services.** No audio is ever sent: everyone plays from their own account, in the service they have on. If it is the host's service, Nota plays the exact same id. Otherwise it looks the song up by title, artists, album and length (plus the ISRC on Spotify) and plays the best match. Songs already in your queue or history are checked first, without a search. Names in Cyrillic, kana, hangul and Latin are compared by sound, and either half of a bilingual title counts; when two titles share no script at all, only the single song of that artist with the same length is taken, as a "Similar version". Length is a gate: up to about 7 s apart counts as the same recording, up to about 20 s is played as a "Similar version", anything further is never played, whatever the title says. A live take, remix or version in another language is a last resort and only by the same artist and of the same length; covers and karaoke never stand in for the original. When the match isn't certain, the chip says so and offers **Wrong song**, which moves on to the next candidate and is remembered for that song (`room_choices.json`); for certain matches the same button is in the dialog. A match that won't play in your country is replaced by the next one. No match means silence, a chip naming the host's track, and waiting for the next one; `nota.log` says why. The host's next track is looked up ahead. If your version is shorter, Nota waits at its end. Either side can switch services without leaving the room. A guest in Spotify mode needs Premium; without it Nota offers to join through YouTube Music. Tracks from a Spotify host need this version of Nota or newer on the guest's side – older ones stay silent and ask to update. Nota's Discord card is off by default in Spotify mode, so send the link from the dialog (a click copies it, and turning the card on opens a room for its button).

The host sends `{videoId, title, artist, cover, positionMs, playing, sentAt}` on every track change, pause and seek, plus every 30 s (more often would keep the relay awake and exhaust the free plan). The service, the Spotify id, length, artists, album, ISRC and the next track travel in the fragment of the `cover` URL (`src/room_track.rs`), so the relay and older versions need no change. Guests aim at `positionMs + (now − sentAt)` with the clock offset measured by ping/pong against the relay, and seek when off by more than 2 s. A guest controls only the volume; playing something of their own leaves the room. If the host disappears, guests are told and leave after 3 minutes; the room itself is deleted 10 minutes after the host is gone. The room code is 128 random bits; only the host holds the publishing secret.

### Last.fm

Settings → **Last.fm → Connect** opens the Last.fm authorization page in your browser. After you allow access, Nota sends "now playing" and scrobbles by the Last.fm rules (track longer than 30 s, played for half its length or 4 minutes).

### Privacy

Nota has no telemetry, and its only server is the optional Listen along relay, which keeps nothing but the current room. It talks only to:

- music.youtube.com and youtube.com – playback, library, lyrics, track details;
- BetterLyrics and LRCLIB – track title, artist and duration are sent to find lyrics;
- Google Translate – only when lyrics translation is on;
- Last.fm – only if you connect it;
- Spotify – only if you connect it. For playlist import Nota reads your own playlists and liked songs; Spotify mode also reads your top and recent tracks, saved albums and followed artists, and plays through Spotify's own player page. Lists stay in memory, the Spotify queue in `session-spotify.json`, the sign-in in Windows Credential Manager. "Disconnect" deletes the sign-in and the queue. It changes your library and playlists only when you press the button. In Spotify mode Nota sends nothing to YouTube Music; track titles go to the lyrics services and, if connected, Last.fm, as in YouTube Music mode;
- the local Discord client – only while the Discord status is on and private mode is off;
- the Listen along relay (Cloudflare) – only while you host or join a room: the current and next track, position and your `listen_name` / Windows user name. As a guest from the other service, Nota searches your own service for the host's tracks by title and artist.

The phone remote listens on your home network only and requires a per-device access key. Listening stats are a local file.

### Phone remote protocol

The remote is plain HTTP on `remote_port` (default 7710) in the LAN; UDP `remote_port + 1` answers `NOTA?` with `{"app":"nota","name","port"}` for discovery.

- **Host check.** Every request must carry `Host` as an IP address or `localhost`; anything else gets `421` (protection against DNS rebinding).
- **Device keys.** Each paired device has its own 128-bit key; the PC stores only its SHA-256. The key travels in the `nota_remote` cookie (`HttpOnly`, `SameSite=Strict`, 90 days, renewed on every visit). A revoked key gets `401`, and its open `/api/events` stream is closed.
- **QR code.** The QR carries a one-time invite `/?t=<invite>` that lives 10 minutes and is replaced by every new QR; opening it creates a device and sets the cookie. `/?t=<device key>` also sets the cookie (the Android app uses it to check that its key still works).
- **Pairing without QR** (Android app, or the "request access" button on the browser's no-access page): `POST /api/pair {"name"}` → `{"data":{"ticket","code"}}`; the PC shows the request with the same 4-digit `code` without stealing focus (a hidden window appears minimized and its taskbar button flashes). Then `POST /api/pair/wait {"ticket"}` from the same IP waits up to 60 s → `{"data":{"token","name"}}` plus the cookie, `403` if denied, `408` on timeout. One request per IP per 10 s (`429`), one pending request at a time (`409`).
- **Commands.** `POST /api/<command>` with JSON arguments → `{"data"}` or `{"error"}`; `GET /api/events` is an SSE stream of `{"event","payload"}`. `sync_plays {"plays","since"}` merges the phone's new listens and returns `{"plays": PC listens with at > since, "cursor"}`; the phone keeps both cursors per PC and resends with a one-day overlap.
- **Party.** Guests need only the party key (128 bits) from its QR. One search per 2 s and one song per 5 s per guest IP, at most 10 songs per guest per party.

### Spotify mode

> [!WARNING]
> **Spotify mode is experimental and optional.** Nota starts with YouTube Music; Spotify mode does nothing until you switch to it, enter your own Client ID and sign in. Playback needs Spotify Premium.
>
> - Some functions of this mode – lyrics, listening together with people on another service, listening statistics, playlist import – may not comply with Spotify's [Developer Terms](https://developer.spotify.com/terms) and [Developer Policy](https://developer.spotify.com/policy). Spotify may restrict or revoke your Client ID or your access.
> - Whether to use it is your decision. You are responsible for complying with the terms of the services you connect, and you use this mode at your own risk.
> - Nota is an independent project. It is not affiliated with, endorsed or sponsored by Spotify, Google/YouTube or Discord. Trademarks belong to their owners.
> - The software is provided "as is", without warranty of any kind, as the [MIT License](./LICENSE) says.

1. In the [Spotify Dashboard](https://developer.spotify.com/dashboard) the owner of a **Premium** account creates an app with the redirect URI `http://127.0.0.1:8898/callback` and the Web API and Web Playback SDK enabled.
2. Anyone else who will sign in is added by email under *User Management* (up to 5 people).
3. In Nota choose **Spotify** in the sidebar, paste the Client ID and sign in. If you signed in before likes and playlists were added, playback keeps working and Nota asks for one more sign-in when you first change something.

Discord shows its own "Listening to Spotify" card when your Spotify account is linked there, and Nota cannot remove it. Nota's own card is therefore off in this mode; if you turn it on in the settings, turn off "Display Spotify as your status" in Discord under Connections.

Lyrics come from BetterLyrics and LRCLIB, not from Spotify, and listening stats are counted from what plays. Spotify's [Developer Policy](https://developer.spotify.com/policy) also restricts combining its content with other services, playing to several listeners at once and joining tracks together: Spotify mode is meant for personal use with your own Client ID, at your own risk.

Spotify does not give third-party apps its recommendations, editorial playlists or play counts, so Nota builds radio, mixes, moods and new releases from search, listeners' public playlists and your own top and saved tracks. Request quotas are small: answers are cached, and a long session of browsing can still run into a limit, which Nota reports. Nota is not affiliated with Spotify.

### Playlist import

- **CSV** – UTF-8 (or Excel's "Unicode text"), any of `,` `;` tab `|` as a delimiter; the first line names the columns, at least `Track Name` and `Artist Name(s)`. Duration makes matching more reliable.
- **Spotify** – only playlists you own and your liked songs. Spotify allows moving a user's own playlists to another service; Nota is not affiliated with Spotify.
- Different versions (live, remix, karaoke…) are never picked silently: they wait for your decision.

### Updates

Release files are signed with Ed25519 (`<file>.sig`, raw 64-byte signature made by `openssl pkeyutl -sign -rawin` in `release.yml` from the `NOTA_UPDATE_KEY` secret). The public key is built into `Nota.exe`. Nota offers only releases whose zip has a signature, downloads the zip and its `.sig` and refuses to install if the signature doesn't match; `Nota-mobile.apk` is replaced only with a valid signature too. `Nota.exe`, `WebView2Loader.dll` and the APK are written to `*.new` and swapped in with a rename (the running files move to `*.old`, removed on the next start). The new `Nota.exe` is started with `--wait-pid <old pid>` and waits for the old process to exit before the single-instance check.

### Limitations

- Library data comes from the same unofficial internal API the YouTube Music website uses. If Google changes it, some screens may break until Nota is updated.
- After changing the Windows theme or scale, the taskbar thumbnail icons update once the window is hidden to the tray and shown again.

### Changelog

**v0.6.0**

- Right-click menu on songs, albums, playlists and artists (also the Menu key and Shift+F10).
- 6-band equalizer with a draggable curve, live spectrum, your own presets and sound effects: underwater, concert hall, around your head and old radio.
- Local files: add music folders from the PC and play them in the same queue as YouTube Music.
- Playlist import into YouTube Music from a CSV file or from your own Spotify playlists.
- Spotify mode (experimental, optional): switch Nota to Spotify and back, each with its own queue. It stays off until you connect it with your own Client ID, and playback needs Spotify Premium. See the disclaimer below.
- Listen along works between YouTube Music and Spotify and finds the matching song for each guest.
- Discord status shows the lyrics in two rows, keeps up with the song and stays visible while the next track loads.
- Sleep timer with a fade, by minutes or at the end of the track, also from the phone remote.
- Smoother long lists, track changes and page switches on high refresh rate displays.
- The window can be moved, resized and closed by its top while the lyrics are open.
- Search page: moods and genres, search history that can be cleared and is not recorded in private mode.
- Optional extras: a moving cover on the Now playing screen, skipping disliked tracks, unloading the window's page in the tray, control from the command line.
- Android: offline downloads for songs, albums and playlists. They need YouTube Music Premium, and the copies stay valid for about 30 days: open Nota with internet at least once a month to renew them.
- Android: one menu for every song, album and playlist (three dots or a long press).
- Android: the app opens faster with saved content, continues the last queue, explains connection problems and scrolls more smoothly.
- Android: no more sound break-ups when the equalizer or volume levelling is on.

Update Nota on the PC first, then the phone app.

**About Spotify mode:** some of its functions (lyrics, listening together with another service, statistics, playlist import) may not comply with Spotify's Developer Terms and Policy, and Spotify may restrict or revoke your Client ID or access. You decide whether to use it, are responsible for complying with the services' terms and use it at your own risk. Nota is an independent project, not affiliated with, endorsed or sponsored by Spotify, Google/YouTube or Discord; trademarks belong to their owners. The software is provided "as is", without warranty (MIT License).

**v0.5.7**

- Phone remote: playing a song from the Home screen while controlling the PC now works again (the PC was silently rejecting the request), so the first song and the following skips respond without the long delay.
- Mini player: fixed extra empty space below the lyrics line on mixed-DPI, scaled multi-monitor setups.

**v0.5.6**

- Resume where you left off on another device: with one sync key on every device, Nota picks up the same track and position. The PC publishes on track/pause change, every 15 seconds and on exit, and resumes paused on start; the Android app mirrors it. It reuses the listen-along relay (a `/sync` endpoint keyed by the shared key) – turn it on in Settings → "Sync across devices".

**v0.5.5**

- Listen along: share a link and friends with Nota play the same track in sync; the host controls play, pause and seek. `nota://listen/…` deep links, a "Listen along" button in the Discord status and a small relay (Cloudflare Worker) with a landing page.
- Lower CPU and RAM use in the background: hidden windows stop drawing, the mini player is created on first use and the idle engine page is unloaded after 15 minutes on pause.
- Mini player opens on the chosen monitor and is never cut off on scaled or mixed-DPI screens.
- Main window keeps its normal size after maximizing, and wide windows keep content in a centered column.
- Now playing without lyrics shows the big cover alone, centered.
- Volume is shown in percent.
- Songs from search and song mixes start a radio from the clicked song, like YouTube Music.
- Update check with an "Update now" button.
- Shelves scroll freely.
- Removed the spectrum visualizer from full-screen lyrics.

**v0.5.0**

- Signed updates: every release file is verified with an Ed25519 signature before installing; files are swapped atomically and `WebView2Loader.dll` is updated too.
- Phone remote: a separate key per device with a paired-devices list (**Disconnect** / **Disconnect all**), a 4-digit pairing code, a one-time QR invite, smarter LAN address choice and protection against foreign `Host` requests.
- Resilience: Nota recovers on its own when YouTube Music is unreachable, reports playback errors, retries lyrics with backoff and keeps offline Last.fm scrobbles for later.
- Discord status works out of the box with a "Listen on YouTube Music" button.
- Snappier UI and safer files: stats and history load off the main thread, configs are written atomically, diagnostics go to `nota.log` (tray → "Open log").
- Party: per-guest limits on searches and songs; keys come from the OS random generator.
- Android: handles a revoked phone, backs off reconnects, allows cleartext HTTP only on the LAN, syncs only new listens.

**v0.4.1**

- Built-in updates: Nota finds new releases on GitHub and installs them with one click.
- Translation fixes in English and Russian ("Loading" instead of "Downloading", YouTube Music terms like Songs, Liked songs, Play next, Save to library).

**v0.4.0**

- First public release: desktop app for Windows and Nota for Android.
- Interface in English, Ukrainian and Russian; follows the system language by default.
- Music videos are replaced with the audio version of the song.
- Mini player with volume slider; mouse buttons 4 / 5 navigate back / forward.
- Android: elapsed and total time in the player bar; the title on "Now playing" opens the album and the artist opens the artist page; songs without lyrics show a large cover with controls.

---

## Support

Found a bug or have a question? Write to the Telegram bot **[@rayde1_bot](https://t.me/rayde1_bot)** – the fastest way to reach the developer. GitHub [issues](https://github.com/whysxserixus/nota/issues) work too.

---

## Special Thanks

- [Tauri](https://tauri.app) – the desktop shell.
- [YouTube Music](https://music.youtube.com) – the music and the web player Nota drives.
- [Better Lyrics](https://github.com/boidushya/better-lyrics) – word-synced lyrics.
- [LRCLIB](https://lrclib.net) – open lyrics database.
- [GeckoView](https://mozilla.github.io/geckoview/) – the engine behind the Android app.
- [Material 3](https://m3.material.io) – design system; [Roboto Flex](https://fonts.google.com/specimen/Roboto+Flex) font (SIL OFL 1.1).

---

## License

Nota is released under the [MIT License](./LICENSE).

YouTube and YouTube Music are trademarks of Google LLC; Spotify is a trademark of Spotify AB. Nota is not affiliated with, endorsed or sponsored by Google, YouTube, Spotify, Discord or Last.fm.
