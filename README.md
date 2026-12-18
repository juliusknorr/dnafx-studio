# dnafx-studio

An open source editor for the DNAfx GiT family of guitar multi-effects pedals (Core, regular, Advanced), written in Rust with a [GPUI](https://www.gpui.rs) interface. Runs natively on Apple Silicon.

Not affiliated with or endorsed by the pedal's manufacturer or vendor. Use at your own risk and keep a backup (`dnafx backup`) before writing to the pedal.

## Status

| Feature | State |
| --- | --- |
| Read all 200 presets | works |
| Backup (raw) and export (official `.phb`) | works |
| Show preset blocks with named parameters | works |
| Switch active preset | works |
| Desktop app: preset search, signal chain, effect picker, rotary knobs, rename, Save to any user slot, .phb import/export, offline backups, USB audio monitor with level meter, undo/redo with a diff against the stored preset, setlist, audio-reactive visuals, .phb library with a changes list, tuner on the USB audio, custom IR manager (import by file or drop, export, delete, try packs live, links to free IR packs), Mac amp running NAM models with a cab IR | works |
| Live block edits (verified on a Core), pedal knob changes shown in the app | works / testing |
| Save to user presets (P151-P200, factory slots refused) | implemented, testing |
| Looper | not possible over USB |

## Crates

- `crates/dnafx`: wire protocol, preset codec, effect catalog, HID transport
- `crates/dnafx-cli`: `dnafx` command line tool
- `crates/dnafx-studio`: GPUI desktop app

```sh
cargo run -p dnafx-cli -- list
cargo run -p dnafx-cli -- show 1
cargo run -p dnafx-cli -- backup ~/dnafx-backup.json
```

## Protocol

USB transport, frame format, preset record, custom IR format and every command the pedal accepts, with what it does and how far it is verified: [docs/protocol.md](docs/protocol.md). The command table lives in [`protocol.rs`](crates/dnafx/src/protocol.rs); the library refuses to send commands that erase data, restart the pedal or start a firmware update.

## Prior art

Several people reverse-engineered this pedal before this project. They are well worth a look, and this one builds on their findings:

| Project | What it is | What this project uses from it |
| --- | --- | --- |
| [ekoppen/dnafx-git-core-editor](https://github.com/ekoppen/dnafx-git-core-editor) (MIT) | Browser editor over WebHID, tested on a Core | Command map: live block edits (`0x82+n`), preset write/save, current-state dump, pedal events, factory/user slot split |
| [lminiero/dnafx-editor](https://github.com/lminiero/dnafx-editor) (MIT) | C editor with CLI, HTTP and WebSocket control, Linux | First captured requests and report chunking |
| [larsn03/dnafx-editor-go](https://github.com/larsn03/dnafx-editor-go) | Go editor with web GUI and AI preset generation | Cross-check of the protocol spec on an Advanced |
| [alvaromr/DNAfx_GiTCore](https://github.com/alvaromr/DNAfx_GiTCore) (MIT) | Browser editor over WebHID: compare, reorder and write presets | Reference for editor features |
| [jblackiex/DNAfx_Hack](https://github.com/jblackiex/DNAfx_Hack) | Preset switching from Raspberry Pi and Android, relay hack for tuner and looper | Finding that tuner and looper have no USB command |
| [glebb/dnafx-preset](https://github.com/glebb/dnafx-preset), [bjgillet/hbdnafx-git](https://github.com/bjgillet/hbdnafx-git), [jblackiex/DNAfx_GiT_CLI](https://github.com/jblackiex/DNAfx_GiT_CLI) | Python tools for preset switching and early protocol notes | Background |

What this project adds: a native desktop app (Rust, GPUI), a typed protocol library with tests against real pedal data, and a logger for the official macOS editor's HID traffic.

`crates/dnafx/catalog.json` (effect names, parameter ranges and slot positions) is generated with `tools/gen-catalog.py` from the official editor's tables.

## Desktop app

```sh
cargo run -p dnafx-studio                      # connects to the pedal
cargo run -p dnafx-studio -- backup.json       # offline, from a `dnafx backup` file
cargo run -p dnafx-studio -- --monitor         # start with the USB audio monitor on
```

macOS app with icon: `crates/dnafx-studio/macos/bundle.sh` builds `target/release/dnafx studio.app` (needs `rsvg-convert` from librsvg); drag it to Applications.

Library: the sidebar's Library tab lists every .phb file in a folder (default `~/Documents/dnafx-backups`, change it with the folder button). Clicking one loads it into the selected slot as an unsaved edit you can undo; a Changes card lists what differs from the stored preset. From the CLI, `dnafx diff 13 lead.phb` (or `backup.json:13`) prints the same comparison.

Keys: ⌘/ shows all shortcuts, and the menu bar lists them too. ⌘Z / ⇧⌘Z undo and redo live edits, ↑ ↓ step through presets, ← → (or a page-turner foot switch sending PageUp/PageDown) step through the setlist, 1-9 turn the nine blocks on or off, ⌘1-⌘4 switch tabs, ⌘S saves, ⌘O / ⌘E import and export a .phb, ⇧⌘M toggles the monitor and ⇧⌘A the Mac amp. Plain keys act only while no text field has focus. Changed knobs and blocks are highlighted against what the pedal has stored. The setlist lives in `~/Library/Application Support/dnafx-studio/setlist.json`.

Monitor: connect the pedal's OTG USB port too (it shows up as a USB audio device, 44.1 kHz stereo) and turn on Monitor at the bottom of the window. The pedal's processed sound plays on the Mac's current output, with a gain control and an L/R peak meter of the pedal's level. Set the OTG level on the pedal above 0, or the stream is silent. The Visuals switch makes the window react to the sound: an oscilloscope in the display, a spectrum strip under the chain, blocks that glow with their part of the spectrum, a drifting background tint and a flash on hard hits. Bluetooth outputs add noticeable latency; macOS may ask for microphone access the first time.

Tuner: the gauge button or ⌘T opens a tuner on the same USB audio, with the nearest string for five tunings and an adjustable A4. It mutes the Mac output while open, and opens and closes by itself when the pedal's own tuner turns on and off.

Mac amp: the Amp tab runs a [NAM](https://www.neuralampmodeler.com/) amp model (`.nam`, drop or pick files; free captures on [TONE3000](https://www.tone3000.com/search?gear=amp&format=nam)) and an optional cab IR on the monitor's audio, with input and output gain. While it is on, the pedal's own AMP and CAB blocks are bypassed so the rest of its chain still runs. The pedal sends no dry signal over USB, so the model gets the pedal's processed sound with those blocks off.

## Capturing the official editor's traffic

`tools/hid-logger` records every HID report the official macOS editor sends and receives, to find commands that are not decoded yet. It runs a re-signed copy of the app; the original is not modified.

```sh
tools/hid-logger/run.sh "/Applications/DNAfx GiT.app" capture.log
tools/hid-logger/decode.py capture.log
```
