# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Overview

`tusic` is a lightweight terminal music player (TUI) built with **ratatui** + **crossterm**. It plays local audio files from a user-configurable set of directories (the OS music dir by default) and searches/downloads songs from YouTube.

## Commands

```bash
cargo run            # build + run the TUI
cargo build          # debug build
cargo build --release # optimized build (strip + LTO, see Cargo.toml [profile.release])
cargo check          # fast type-check without producing a binary
cargo clippy         # lint
cargo fmt            # format
cargo test           # run unit tests (playlist.rs, collate.rs, library.rs, config.rs)
```

There are unit tests in `playlist.rs` (playlist navigation, repeat/shuffle, folder loop, extension matching), `collate.rs` (Turkish sort order), `library.rs` (recursive scan, folder rows; uses a temp dir) and `config.rs` (TOML round-trip, download-dir resolution). They have no audio/terminal/network dependencies.

Runtime requirements: **ffmpeg** must be on `PATH` (used by yt-dlp for downloads). On first run the app auto-downloads the `yt-dlp` binary (~36MB) into `~/.config/tusic/`. This download happens in `main.rs` **before** the TUI takes over the terminal — intentionally, so the progress output is visible and doesn't look like a freeze.

## Architecture

This is a strict **Elm / Model-Update-Message (MVU)** architecture. Understanding the message loop is the key to working here.

- **`main.rs`** — entry point. Parses CLI args (`cli.rs`, clap), loads `Config`, constructs the `YoutubeService` (which may download yt-dlp) *before* entering the TUI, then builds the `RodioBackend` and `App` and runs it via `ratatui::run`.
- **`model.rs`** — `Model` is the single source of truth (playlist, playback state, `volume: u8`, repeat/shuffle, `UiState`, `SearchState`, and the live `Config`). It is plain data and never performs side effects. Log messages live in a `VecDeque<String>` capped at `MAX_LOG_MESSAGES`. `UiState` stores per-panel `*_viewport` row counts that the render layer refreshes every frame so scrolling math stays correct at any terminal size, plus a free-running `anim_tick: u64` (bumped every `Tick`) that drives time-based UI animations such as the download skeleton shimmer. `UiState` also holds the Settings-popup editing state (`SettingsState`, `SettingsField`).
- **`msg.rs`** — the `Message` enum is the only way state changes. Every key press, async result, and file event becomes a `Message`. This includes the full Settings-popup message set (`Settings*`) and YouTube search/download messages.
- **`update.rs`** — `update(model, msg, player, yt_service, task, media_controls, watcher)` is the **only** place the `Model` mutates and side effects happen. It returns a follow-up `Message`; `App::run` re-feeds the result back into `update` until it returns `None`/`Tick`. This chaining is how one action triggers the next (e.g. `PlayPause` returns `Play` or `Pause`). Media controls are optional (`Option<MediaControls>`) — if the platform/session didn't provide them, metadata updates are silently skipped. The `watcher` is passed in so saving settings can re-point the file watcher at the new directories. `read_tracks(config)` (re)scans the library via `library::scan`.
- **`app.rs`** — `App<T: AudioBackend>` owns the runtime. `App::new(backend, yt_service, config)` takes an already-constructed `YoutubeService` and the loaded `Config`. The main loop refreshes viewport sizes from the real layout, draws, polls crossterm events (40ms), maps keys → `Message` in `handle_key` (mapping depends on `model.ui.active_panel`, `show_logs`, the Settings popup, and the delete-confirm popup), calls `update`, then drains the `task_rx` channel for async results. `Tick` (every 40ms when nothing else happens) advances `anim_tick`, drives playback position updates, and auto-advances to the next track.

### Library tree
`library.rs` scans the directories recursively into a flat `Playlist` in tree order (folders first, then files; `collate.rs::sort_key` gives Turkish alphabetical order). `Track::depth` is the number of folders below the scan directory. The playlist panel renders `model.rows` (`Row::Folder` | `Row::Track(playlist index)`), derived from the playlist and `model.expanded`; call `model.rebuild_rows()` after changing either. **`model.ui.selected` indexes `rows`, while `current_index` and `confirm_delete` index the playlist.** `set_tracks` carries all three over by path. `RepeatMode::Folder` limits next/prev/shuffle to the current track's own folder.

### Async tasks
Long-running work (YouTube search, downloads) never blocks the UI loop. `task.rs` `Task::spawn` runs a future on a dedicated OS thread via `smol::block_on(async_compat::Compat::new(..))` and sends the result back as a `Message` through an `mpsc` channel. The pattern: `update` spawns a task that returns e.g. `Message::YoutubeDownloadResult`, which a later `update` call handles. `async-compat` bridges the tokio-based youtube crates onto smol.

### Audio
`audio/mod.rs` defines the `AudioBackend` trait (play/pause/seek/load/position/duration, `set_volume(u8)`). `App` is generic over it. The only implementation is `audio/rodio.rs` (`RodioBackend`), backed by **rodio** with symphonia decoders. Track duration is read from the same rodio `Decoder` used for playback (`total_duration()`) — there is no separate decoder module. Supported extensions are in `playlist.rs::SUPPORTED_EXTENSIONS` (`mp3, wav, m4a, aac`); rodio currently lacks ogg/opus/flac/etc.

### Configuration
`config.rs` `Config` is persisted as TOML at `~/.config/tusic/config.toml` (`serde` + `toml`). Fields: `scan_dirs: Vec<String>` (all scanned for music; **the first entry is the download target**) and `use_current_dir: bool` (also treat the launch directory as primary). `resolved_dirs()` returns the deduped, existing-or-created directory list in priority order; `download_dir()` is the first of those. The defaults come from `dirs::audio_dir()` (e.g. `~/Music`). Config is edited in-app via the **Settings popup** (`c`), whose editable working copy lives in `model.rs::SettingsState` and is committed to `Config`/disk only on save.

### YouTube
`youtube/mod.rs` `YoutubeService`: uses **rusty_ytdl** for *searching* (good at it) and the **yt-dlp** binary for *downloading* (rusty_ytdl downloads poorly — this split is intentional). Downloads prefer m4a/AAC and fall back to mp3, and land in `config.download_dir()`. `SearchState` (defined here) carries the query, results, `is_loading`, `is_downloading`, and an `error` string.

### File watching
`watcher.rs` `Watcher` wraps the cross-platform **`notify`** crate (inotify on Linux, FSEvents on macOS, ReadDirectoryChangesW on Windows) over the configured directories (`config.resolved_dirs()`). Create/remove/rename events emit `Message::FileChanged`, which sets `model.library_dirty`; the next `Tick` does one full re-scan via `read_tracks()`. Directories are watched recursively. `Watcher::set_paths` re-points the watch set live when the directories change in Settings.

### Media controls
`souvlaki` (`MediaControls`) integrates with the OS/desktop media keys via D-Bus (dbus name `tusic`, display name `Tusic`). Its event callback feeds back into the same `mpsc` channel as `Message::Next`/`PlayPause`/etc. Crucially, `update_media_controls` in `update.rs` also reports playback **status** (`Playing`/`Paused`/`Stopped`) and position — without this the MPRIS layer assumes the player is stopped and won't route media keys back to us. Metadata is best-effort: failures are ignored so playback isn't affected.

### UI
`ui/` modules are pure render functions (`render_playlist`, `render_player`, `render_search_input`/`render_search_results`, `render_logs`, `render_help`, `render_settings`). `ui/layout.rs::calculate_layout` computes all `Rect`s for the current frame based on which panels are toggled on (left column = now-playing + playlist; right column = YouTube search input + results), and is also where the per-panel viewport row counts get fed back into the model. The in-app **logs panel** (toggle `l`) shows `model.ui.log_messages` — `model.add_log(..)` is the primary debugging tool since stdout is owned by the TUI.

While a YouTube download is in flight (`model.search.is_downloading`), `render_search_results` (right-side panel) clears the stale results and shows an animated **loading placeholder** in their place: three solid `ratatui::symbols::shade::FULL` blocks stacked vertically, each "breathing" (fading transparent ⇄ opaque) in place — no horizontal motion. The pulse follows an eased opacity curve (`[0,25,50,75,100,100,100,75,50,25,0,0]`, percent) advanced by `model.ui.anim_tick`, and each block is one curve-step ahead of the one above it (starting at 25%/50%/75%) so they ripple downward. Opacity maps to a grey level (0 ⇒ invisible against the terminal background). When the download completes the results list returns. (The left-side playlist is intentionally left untouched.)

### Key bindings reference
Defined in `app.rs::handle_key`. Behavior is panel-aware (`ActivePanel::Playlist | SearchInput | SearchResults`) and modal: the Settings popup and the delete-confirmation popup each capture all input while open. Highlights:
- `Tab` cycles panels, `y` toggles the YouTube pane, `?` help, `l` logs, `c` Settings, `q`/`Esc` quit/escape.
- Playlist panel: `space` play/pause, `+`/`-` volume, `←`/`→` seek ∓5s, `Ctrl+←`/`Ctrl+→` prev/next, `r` cycle repeat, `s` shuffle, `d`/`Delete` delete the selected track (opens a confirm popup), arrows/PageUp/PageDown/Home/End to navigate, `Enter` play the selected track or expand/collapse the selected folder.
- Search input: typing edits the query, `Enter` searches. Search results: `Enter` downloads the selected result.
