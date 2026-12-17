# dnafx-studio

An open source editor for the DNAfx GiT family of guitar multi-effects pedals (Core, regular, Advanced), written in Rust with a [GPUI](https://www.gpui.rs) interface. Runs natively on Apple Silicon.

Not affiliated with or endorsed by the pedal's manufacturer or vendor. Use at your own risk and keep a backup (`dnafx backup`) before writing to the pedal.

## Status

| Feature | State |
| --- | --- |
| Read all 200 presets | works |
| Backup (raw) and export (official `.phb`) | works |
| Show preset blocks with named parameters | works |
| Switch active preset | sent, confirmation pending |
| Desktop app: preset list, signal chain, parameter editor, offline backups | first version |
| Upload / rename presets, live parameter edits | not yet |
| Custom IR upload | not yet |
| Tuner, looper | not possible over USB |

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

The pedal is a USB HID device (`0483:5703`) with 64-byte reports. Byte 0 of each report is the number of payload bytes that follow. The payload is a stream of frames:

```text
aa 55 | len: u16 LE | cmd | args... | crc: u16 BE
```

The checksum is CRC-16/GSM (poly `0x1021`, init `0`, xorout `0xffff`) over the length, command and args. Replies use the request's command with the top bit cleared (`0xa0` -> `0x20`). See [`frame.rs`](crates/dnafx/src/frame.rs), [`usb.rs`](crates/dnafx/src/usb.rs) and [`preset.rs`](crates/dnafx/src/preset.rs).

## Credits

- [lminiero/dnafx-editor](https://github.com/lminiero/dnafx-editor) (MIT) for the first captured requests and the preset layout
- [bjgillet/hbdnafx-git](https://github.com/bjgillet/hbdnafx-git) and [jblackiex/DNAfx_Hack](https://github.com/jblackiex/DNAfx_Hack) for early protocol notes

`crates/dnafx/catalog.json` (effect names, parameter ranges and slot positions) is generated with `tools/gen-catalog.py` from the official editor's tables.

## Desktop app

```sh
cargo run -p dnafx-studio                      # connects to the pedal
cargo run -p dnafx-studio -- backup.json       # offline, from a `dnafx backup` file
```

## Capturing the official editor's traffic

`tools/hid-logger` records every HID report the official macOS editor sends and receives, to find commands that are not decoded yet. It runs a re-signed copy of the app; the original is not modified.

```sh
tools/hid-logger/run.sh "/Applications/DNAfx GiT.app" capture.log
tools/hid-logger/decode.py capture.log
```
