# Boring Notch for Wayland

A small Rust/GTK 3 overlay for Linux. Hover at the top center of either display to open it. When nothing is playing, it stays hidden; during playback, a tiny cover and waveform are visible even without hover. Pausing hides the compact view. The bars are decorative and never record or sample audio.

This is an independent Linux app inspired by [Boring Notch for macOS](https://github.com/TheBoredTeam/boring.notch), not a port of its Swift code. See [NOTICE](NOTICE) for attribution.

## Build and run

You need Linux, a Wayland compositor that supports layer-shell (tested on Hyprland), Rust via current stable Cargo, a linker and pkg-config, GTK 3 and gtk-layer-shell. X11, GNOME's Mutter, macOS and Windows are not supported.

**Debian/Ubuntu:** `sudo apt install build-essential pkg-config libgtk-3-dev libgtk-layer-shell-dev`

**Arch/CachyOS:** `sudo pacman -S --needed base-devel gtk3 gtk-layer-shell`

```sh
cargo build --release --locked
./notch
```

The launcher runs in the foreground; stop it with Ctrl+C. It doesn't install packages, change Waybar or compositor config, or add a startup item. The binary is at `target/release/boring-notch` and can also be run directly. To remove the app, close it and delete the checkout. If you also want to remove reminders, shelf entries and preferences, remove only its `boring-notch` directory inside `${XDG_DATA_HOME:-$HOME/.local/share}`.

| Tab | What it does | Optional runtime tools |
| --- | --- | --- |
| Media | MPRIS controls, volume, artwork and waveform | `playerctl` for playback; WirePlumber's `wpctl` for volume; `curl` for supported remote artwork |
| Shelf | Drag in files, links or text for reuse; optional local persistence | `xdg-open`, `wl-copy`, `pdftoppm`, `ffmpegthumbnailer`; Blip from PATH via `systemd-run --user` |
| Timer | Presets, start/pause/reset | `notify-send` |
| Agenda | Local date navigation, read-only Todoist and calendar, today and overdue | Opt-in executable helpers below |
| Tasks | Set a local reminder using text from your clipboard | `wl-paste`, `notify-send` |
| Devices | Battery, Bluetooth launcher, microphone mute, brightness and a local video mirror | `blueman-manager`, `wpctl`, `brightnessctl`, `ffmpeg` |

GTK uses installed fonts. Geist and JetBrainsMono Nerd Font give the intended typography and icon coverage. This repository bundles neither.

## Optional helpers

Set an absolute executable path for each helper you actually want. The widget invokes helpers directly without a shell and stops waiting after 20 seconds. Helpers run as you; only use a script or binary you trust. They can read from a local integration you already run, but this repo contains no credentials, client accounts, or example requests to external services.

- `NOTCH_TODOIST_HELPER`: called without arguments. Writes a JSON array of active tasks with `id`, `content`, `priority` and nullable `due` fields. Each `due` can include an ISO date or datetime and optional time zone; a deadline is used when no due date exists. The helper is responsible for pagination.
- `NOTCH_CALENDAR_HELPER`: receives one local date as `YYYY-MM-DD`. Writes a JSON object like `{"status":"ok","events":[{"start":"2030-01-02T09:30:00","summary":"Example event"}]}`. Explicit empty results use an empty array. Helper failures do not affect other tabs.

Try the interface locally with inert fixtures:

```sh
NOTCH_TODOIST_HELPER="$PWD/examples/todoist.sh" \
NOTCH_CALENDAR_HELPER="$PWD/examples/calendar.sh" \
./notch
```

Use `--check-todoist` to test a helper without launching GTK; it prints only the record count. On the desktop, **Hide previews** suppresses agenda summaries outside the Agenda tab.

## Customize

| Variable | Default | Definition |
| --- | --- | --- |
| `NOTCH_WIDTH` | 688 | Minimum expansion width, 672–950 px |
| `NOTCH_TRIGGER` | 180 | Width of the invisible top-edge hover strip |
| `NOTCH_DELAY` | 125 | Hover-to-open delay, in ms |
| `NOTCH_TAB` | Media | Initial tab; case sensitive |
| `NOTCH_SWIPE` | 400 | Minimum supported swipe velocity for changing tabs |
| `NOTCH_SAVE_SHELF` | 0 | Set to 1 to opt into local shelf persistence |
| `NOTCH_BIN` | Built release binary | Optional executable path used by `./notch` |

**Reduce motion** stops the waveform animation and makes the panel open and close without transitions. **Return to Home** resets to Media after dismissal.

## Split workspaces around the notch

Hyprland 0.57 or newer can optionally show numbered desktops on both sides of the center instead of underneath the compact panel. The strip updates from Hyprland IPC, marks each monitor’s own active desktop, and supports click and scroll. If the set is wider than the monitor, it shows a moving range around the active workspace; scroll can still reach the rest. It does not manage special or named workspaces.

Set `NOTCH_SPLIT_WORKSPACES=1` when starting the app. If your bar already includes a centered workspace module, remove only that module from your bar configuration to avoid duplicates. The app does not touch your bar config. It reserves no screen space, and the expanded panel starts below the workspace strip.

Set `NOTCH_WORKSPACE_IDS` to a comma-separated list if you want empty numbered slots to stay visible (for example, `1,2,3,4,5`). Otherwise it uses the currently existing workspaces. If your top bar is more than 32 logical pixels high, set `NOTCH_BAR_HEIGHT` in logical pixels to leave enough room above the expanded panel.

## Data and limitations

Reminders, favorites, choices and any saved shelf entries are plain local JSON under the app's XDG data directory. Calendar and Todoist data are kept in memory. The shelf stores references, not duplicates of the original files. It can ask your file manager or browser to open an item; choosing Blip launches its own recipient picker, not an automatic transfer.

Player-supplied artwork can come from local files or an allowlist of HTTPS image hosts. Other artwork falls back to a drawn vinyl record. The app doesn't auto-play anything. The camera is off until you click the mirror in Devices, only shows local frames for `/dev/video0`, and stops when the view is hidden. Native macOS integrations aren't implemented.

## Verification

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
./notch --version
```

CI runs headless on Linux. Tests include Cairo rendering with synthetic artwork, waveform motion/pause, compact hitboxes, shelf dismissal logic, timer expiry, MPRIS parsing and calendar/Todoist data handling. Actual display behavior depends on the compositor.

## Source availability

This source is public for inspection. No open-source license has been granted for this repository. The upstream macOS project and third-party dependencies have their own licenses.
