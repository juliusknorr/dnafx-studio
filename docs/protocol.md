# DNAfx GiT Core USB protocol

Everything this project knows about talking to the pedal. The tables below are generated from [`protocol.rs`](../crates/dnafx/src/protocol.rs) (`COMMANDS`, `EVENTS`); a test fails when they drift apart. To refresh them: `DNAFX_UPDATE_DOCS=1 cargo test -p dnafx`.

## Transport

The pedal is a USB HID device (`0483:5703`) with 64-byte reports and no report id. Byte 0 of each report is the number of payload bytes that follow (1-63). The payloads form a stream of frames:

```text
aa 55 | len: u16 LE | cmd | args... | crc: u16 BE
```

`len` counts `cmd` and `args`. The checksum is CRC-16/GSM (poly `0x1021`, init `0`, xorout `0xffff`) over `len`, `cmd` and `args`. Replies mostly use the request's command with the top bit cleared (`a0` -> `20`); IR steps echo `b5`. Code: [`frame.rs`](../crates/dnafx/src/frame.rs), [`usb.rs`](../crates/dnafx/src/usb.rs).

The OTG port is a separate USB audio device ("DNAfx GiT Core", 2 in / 2 out, 44.1 kHz) carrying the processed sound.

## Preset record

159 bytes, integers u16 little endian ([`preset.rs`](../crates/dnafx/src/preset.rs)):

```text
slot: u8 | name: [u8; 14] space padded | 9 blocks | exp: [u16; 6]
block: on: u16 | effect: u16 | params: [u16; n]   n = 4, 3, 6, 5, 3, 9, 7, 7, 4
```

Blocks in order: FX/COMP, DS/OD, AMP, CAB, NS GATE, EQ, MOD, DELAY, REVERB. `exp`: MODULE_CTRL, PARA_CTRL, FUN_SWITCH, VOL_SWITCH, VOL_MIN, VOL_MAX. Signed parameter ranges are stored as `value - min`. P001-P150 are the factory bank, P151-P200 user presets.

## Custom IRs

20 named slots (`c1`); the CAB block lists ten of them as effects 26-35. An IR is 512 samples, 24 bit, 44.1 kHz, sent with `b5` in five steps, each answered with `b5 <step>` ([`ir.rs`](../crates/dnafx/src/ir.rs)):

```text
b5 00 slot 01 01   start (slot 0-9); delete is b5 00 slot 00 00
b5 01 name[16]     NUL padded
b5 02 high[512]    bits 23..16 of every sample
b5 03 mid[512]     bits 15..8
b5 04 low[512]     bits 7..0
```

CAB slot `n` (1-10) is name entry `10 + n`; entries 1-10 belong to the first ten chunks below (2048 bytes each), purpose unknown.

`c0` reads the whole bank back as 23 `39` replies, each `index, data`:

```text
00-09  2048 bytes each   unknown, all zero on a stock pedal
0a-13  1536 bytes each   CAB slot 1-10: high, mid and low planes as uploaded
14-15  10 × name[16]     name entries 1-10, 11-20
16     6 bytes           unknown
```

## Commands and events

Effect: **Read** only answers, **Live** changes the working state, **Write** stores to flash, **Forbidden** erases data, restarts the pedal or starts an update; the library refuses to send those. Status: **Verified** used here on a Core, **Known** purpose known but unused or unchecked, **Guess** accepted by the pedal, purpose a guess.

<!-- commands:start -->
| Cmd | Name | Args | Reply | Effect | Status | What it does |
| --- | --- | --- | --- | --- | --- | --- |
| `00` | IDENTIFY | none | `01`: model, versions | Read | Verified | Model name and firmware versions. Send the wake report `06 ab 5b 00 00 ff ff` first. |
| `82`-`8a` | SET_BLOCK | u16 words: on, effect, params | event `02`-`0a` | Live | Verified | Live change of block 0-8 (FX/COMP to REVERB) in the working preset. |
| `8b` | WIPE |  |  | Forbidden | Known | Erases stored data and restarts the pedal. |
| `8c` | GET_STATE | none | `0c` | Read | Verified | Short status reply. |
| `8d` | SET_EXP_OPTIONS | 3 flags, u8, u16 |  | Live | Guess | Expression pedal options. |
| `96` | SELECT_PRESET | slot | event `16` | Live | Verified | Switch to preset 1-200; unsaved edits are dropped. |
| `97` | SAVE_CURRENT | slot, name[14] | `17` | Write | Known | Store the working preset in a user slot. |
| `98` | SET_EXP | u16 module ≤ 8, u16 param ≤ 60, u16 switch ≤ 1 |  | Live | Guess | Which block and parameter the expression pedal controls. |
| `a0` | GET_PRESETS | none | 200 × `20`, then `32` | Read | Verified | All 200 preset records. |
| `a1` | GET_PRESET | slot | `21`: record | Read | Verified | One preset record. |
| `a3` | SAVE_OTHER | slot, name[14] |  | Write | Known | Store the working preset in another user slot. |
| `a4` | SET_INPUT_LEVEL | u16 ≤ 21 |  | Live | Guess | Input level. |
| `a5` | SET_A5 | u16 ≤ 20 |  | Live | Guess | A system value from 0 to 20. |
| `a6` | SET_A6 | u16 0/1 |  | Live | Guess | A system switch. |
| `a7` | SET_OTG_LEVEL | u16 ≤ 21 |  | Live | Guess | USB audio (OTG) level. |
| `b0` | GET_CURRENT | 0 | `30`: slot, page, blocks, exp | Read | Verified | The working preset, including unsaved edits. |
| `b1` | B1 |  |  | Live | Guess | Unknown. |
| `b2` | B2 |  | `32`: 5 × u16 | Read | Known | Returns five u16 values (9, 19, 1, 1, 19 on a stock pedal), meaning unknown. |
| `b3` | B3 |  |  | Live | Guess | Unknown, probably expression pedal related. |
| `b4` | SHOW_PAGE | page, 0 |  | Live | Verified | Pedal screen page; block i is page 6 + i. |
| `b5` | IR | step, data | `b5` step | Write | Known | Custom IR upload and delete, see `ir.rs`. |
| `b7` | B7 | sub-command, ... | `b7` | Live | Guess | Unknown, has sub-commands. |
| `b9` | B9 |  |  | Live | Guess | Unknown. |
| `ba` | UPDATE |  |  | Forbidden | Known | Starts a firmware update. |
| `bb` | RESTART |  |  | Forbidden | Known | Restarts the pedal. |
| `c0` | GET_IR_BANK |  | 23 × `39`: index, data | Read | Verified | All custom IR data: 10 × 2048 bytes, 10 × 1536 bytes, 2 × 10 names[16], then 6 bytes. |
| `c1` | GET_IR_NAMES | 0 or 1 | `41`: 20 × name[16] | Read | Verified | Custom IR slot names. |
| `c2` | C2 |  |  | Forbidden | Known | One of C2, C4 and C5 restarts the pedal; all three are refused. |
| `c3` | WRITE_PRESET | 159-byte record | `43` | Write | Verified | Store a full preset record; this library refuses P001-P150. |
| `c4` | C4 |  |  | Forbidden | Known | One of C2, C4 and C5 restarts the pedal; all three are refused. |
| `c5` | C5 |  |  | Forbidden | Known | One of C2, C4 and C5 restarts the pedal; all three are refused. |

| Event | Meaning |
| --- | --- |
| `02`-`0a` | Block 0-8 changed on the pedal: u16 words like SET_BLOCK. |
| `16` | Preset selected on the pedal: slot. |
| `34` | Pedal screen changed: u8 screen, 0. `05` preset view, `12` tuner, `19` IR transfer. No tuner readings are sent. |
<!-- commands:end -->
