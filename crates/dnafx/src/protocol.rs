//! Requests and events. Command map from ekoppen/dnafx-git-core-editor (MIT),
//! checked against a DNAfx GiT Core.
//!
//! Replies use the request's command with the top bit cleared.

use crate::catalog::catalog;
use crate::frame::Message;
use crate::preset::{Block, NAME_SIZE, Preset};

/// P001-P150 hold the factory bank, P151-P200 are user presets.
pub const USER_SLOTS: std::ops::RangeInclusive<u8> = 151..=200;

pub mod cmd {
    pub const IDENTIFY: u8 = 0x00;
    pub const MODULE_BASE: u8 = 0x82;
    pub const GET_STATE: u8 = 0x8c;
    pub const SELECT_PRESET: u8 = 0x96;
    pub const SAVE_CURRENT: u8 = 0x97;
    pub const GET_PRESETS: u8 = 0xa0;
    pub const GET_PRESET: u8 = 0xa1;
    pub const GET_CURRENT: u8 = 0xb0;
    pub const PAGE: u8 = 0xb4;
    pub const GET_IR_BANK: u8 = 0xc0;
    /// Reply to [`GET_IR_BANK`], one per chunk: index, data.
    pub const IR_BANK_REPLY: u8 = 0x39;
    pub const GET_USER_SLOTS: u8 = 0xc1;
    pub const WRITE_PRESET: u8 = 0xc3;
}

/// How far a command is understood.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Used by this project and checked on a DNAfx GiT Core.
    Verified,
    /// Known what it does, not yet used or checked here.
    Known,
    /// Accepted by the pedal, purpose a guess.
    Guess,
}

/// What a command does to the pedal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Only answers.
    Read,
    /// Changes the working state (sound, screen, settings); a preset change is lost unless saved.
    Live,
    /// Stores to flash.
    Write,
    /// Erases data, restarts or enters firmware update. [`crate::usb::Pedal`] refuses to send it.
    Forbidden,
}

pub struct CommandInfo {
    pub cmd: u8,
    /// Last command of a range (`0x82..=0x8a`), else `cmd`.
    pub last: u8,
    pub name: &'static str,
    pub args: &'static str,
    pub reply: &'static str,
    pub effect: Effect,
    pub status: Status,
    pub about: &'static str,
}

#[allow(clippy::too_many_arguments)]
const fn command(
    cmd: u8,
    last: u8,
    name: &'static str,
    args: &'static str,
    reply: &'static str,
    effect: Effect,
    status: Status,
    about: &'static str,
) -> CommandInfo {
    CommandInfo {
        cmd,
        last,
        name,
        args,
        reply,
        effect,
        status,
        about,
    }
}

use Effect::*;
use Status::*;

/// Every command the pedal accepts. Others (`a8`-`af`, `b6`, `b8`, `bc`-`bf`) are ignored by it.
pub const COMMANDS: &[CommandInfo] = &[
    command(
        0x00,
        0x00,
        "IDENTIFY",
        "none",
        "`01`: model, versions",
        Read,
        Verified,
        "Model name and firmware versions. Send the wake report `06 ab 5b 00 00 ff ff` first.",
    ),
    command(
        0x82,
        0x8a,
        "SET_BLOCK",
        "u16 words: on, effect, params",
        "event `02`-`0a`",
        Live,
        Verified,
        "Live change of block 0-8 (FX/COMP to REVERB) in the working preset.",
    ),
    command(
        0x8b,
        0x8b,
        "WIPE",
        "",
        "",
        Forbidden,
        Known,
        "Erases stored data and restarts the pedal.",
    ),
    command(
        0x8c,
        0x8c,
        "GET_STATE",
        "none",
        "`0c`",
        Read,
        Verified,
        "Short status reply.",
    ),
    command(
        0x8d,
        0x8d,
        "SET_EXP_OPTIONS",
        "3 flags, u8, u16",
        "",
        Live,
        Guess,
        "Expression pedal options.",
    ),
    command(
        0x96,
        0x96,
        "SELECT_PRESET",
        "slot",
        "event `16`",
        Live,
        Verified,
        "Switch to preset 1-200; unsaved edits are dropped.",
    ),
    command(
        0x97,
        0x97,
        "SAVE_CURRENT",
        "slot, name[14]",
        "`17`",
        Write,
        Known,
        "Store the working preset in a user slot.",
    ),
    command(
        0x98,
        0x98,
        "SET_EXP",
        "u16 module ≤ 8, u16 param ≤ 60, u16 switch ≤ 1",
        "",
        Live,
        Guess,
        "Which block and parameter the expression pedal controls.",
    ),
    command(
        0xa0,
        0xa0,
        "GET_PRESETS",
        "none",
        "200 × `20`, then `32`",
        Read,
        Verified,
        "All 200 preset records.",
    ),
    command(
        0xa1,
        0xa1,
        "GET_PRESET",
        "slot",
        "`21`: record",
        Read,
        Verified,
        "One preset record.",
    ),
    command(
        0xa3,
        0xa3,
        "SAVE_OTHER",
        "slot, name[14]",
        "",
        Write,
        Known,
        "Store the working preset in another user slot.",
    ),
    command(
        0xa4,
        0xa4,
        "SET_INPUT_LEVEL",
        "u16 ≤ 21",
        "",
        Live,
        Guess,
        "Input level.",
    ),
    command(
        0xa5,
        0xa5,
        "SET_A5",
        "u16 ≤ 20",
        "",
        Live,
        Guess,
        "A system value from 0 to 20.",
    ),
    command(
        0xa6,
        0xa6,
        "SET_A6",
        "u16 0/1",
        "",
        Live,
        Guess,
        "A system switch.",
    ),
    command(
        0xa7,
        0xa7,
        "SET_OTG_LEVEL",
        "u16 ≤ 21",
        "",
        Live,
        Guess,
        "USB audio (OTG) level.",
    ),
    command(
        0xb0,
        0xb0,
        "GET_CURRENT",
        "0",
        "`30`: slot, page, blocks, exp",
        Read,
        Verified,
        "The working preset, including unsaved edits.",
    ),
    command(0xb1, 0xb1, "B1", "", "", Live, Guess, "Unknown."),
    command(
        0xb2,
        0xb2,
        "B2",
        "",
        "`32`: 5 × u16",
        Read,
        Known,
        "Returns five u16 values (9, 19, 1, 1, 19 on a stock pedal), meaning unknown.",
    ),
    command(
        0xb3,
        0xb3,
        "B3",
        "",
        "",
        Live,
        Guess,
        "Unknown, probably expression pedal related.",
    ),
    command(
        0xb4,
        0xb4,
        "SHOW_PAGE",
        "page, 0",
        "",
        Live,
        Verified,
        "Pedal screen page; block i is page 6 + i.",
    ),
    command(
        0xb5,
        0xb5,
        "IR",
        "step, data",
        "`b5` step",
        Write,
        Known,
        "Custom IR upload and delete, see `ir.rs`.",
    ),
    command(
        0xb7,
        0xb7,
        "B7",
        "sub-command, ...",
        "`b7`",
        Live,
        Guess,
        "Unknown, has sub-commands.",
    ),
    command(0xb9, 0xb9, "B9", "", "", Live, Guess, "Unknown."),
    command(
        0xba,
        0xba,
        "UPDATE",
        "",
        "",
        Forbidden,
        Known,
        "Starts a firmware update.",
    ),
    command(
        0xbb,
        0xbb,
        "RESTART",
        "",
        "",
        Forbidden,
        Known,
        "Restarts the pedal.",
    ),
    command(
        0xc0,
        0xc0,
        "GET_IR_BANK",
        "",
        "23 × `39`: index, data",
        Read,
        Verified,
        "All custom IR data: 10 × 2048 bytes, 10 × 1536 bytes, 2 × 10 names[16], then 6 bytes.",
    ),
    command(
        0xc1,
        0xc1,
        "GET_IR_NAMES",
        "0 or 1",
        "`41`: 20 × name[16]",
        Read,
        Verified,
        "Custom IR slot names.",
    ),
    command(
        0xc2,
        0xc2,
        "C2",
        "",
        "",
        Forbidden,
        Known,
        "One of C2, C4 and C5 restarts the pedal; all three are refused.",
    ),
    command(
        0xc3,
        0xc3,
        "WRITE_PRESET",
        "159-byte record",
        "`43`",
        Write,
        Verified,
        "Store a full preset record; this library refuses P001-P150.",
    ),
    command(
        0xc4,
        0xc4,
        "C4",
        "",
        "",
        Forbidden,
        Known,
        "One of C2, C4 and C5 restarts the pedal; all three are refused.",
    ),
    command(
        0xc5,
        0xc5,
        "C5",
        "",
        "",
        Forbidden,
        Known,
        "One of C2, C4 and C5 restarts the pedal; all three are refused.",
    ),
];

/// Messages the pedal sends on its own.
pub const EVENTS: &[(u8, u8, &str)] = &[
    (
        0x02,
        0x0a,
        "Block 0-8 changed on the pedal: u16 words like SET_BLOCK.",
    ),
    (0x16, 0x16, "Preset selected on the pedal: slot."),
    (
        0x34,
        0x34,
        "Pedal screen changed: u8 screen, 0. `05` preset view, `12` tuner, `19` IR transfer. No tuner readings are sent.",
    ),
];

pub fn command_info(cmd: u8) -> Option<&'static CommandInfo> {
    COMMANDS.iter().find(|c| (c.cmd..=c.last).contains(&cmd))
}

/// Commands that erase data, restart the pedal or start an update.
pub fn is_forbidden(cmd: u8) -> bool {
    command_info(cmd).is_some_and(|c| c.effect == Forbidden)
}

/// The command and event tables as Markdown, for `docs/protocol.md`.
pub fn markdown() -> String {
    let hex = |a: u8, b: u8| {
        if a == b {
            format!("`{a:02x}`")
        } else {
            format!("`{a:02x}`-`{b:02x}`")
        }
    };
    let mut out = String::from(
        "| Cmd | Name | Args | Reply | Effect | Status | What it does |\n| --- | --- | --- | --- | --- | --- | --- |\n",
    );
    for c in COMMANDS {
        out += &format!(
            "| {} | {} | {} | {} | {:?} | {:?} | {} |\n",
            hex(c.cmd, c.last),
            c.name,
            c.args,
            c.reply,
            c.effect,
            c.status,
            c.about
        );
    }
    out += "\n| Event | Meaning |\n| --- | --- |\n";
    for (a, b, about) in EVENTS {
        out += &format!("| {} | {about} |\n", hex(*a, *b));
    }
    out
}

/// Display page of a block on the pedal's screen.
pub fn block_page(block: usize) -> u8 {
    6 + block as u8
}

fn words(values: impl IntoIterator<Item = u16>) -> Vec<u8> {
    values.into_iter().flat_map(u16::to_le_bytes).collect()
}

pub fn select_preset(slot: u8) -> Message {
    Message::new(cmd::SELECT_PRESET, [slot])
}

pub fn show_page(page: u8) -> Message {
    Message::new(cmd::PAGE, [page, 0])
}

/// Live change of one block in the pedal's working memory (not saved).
pub fn set_block(index: usize, block: &Block) -> Message {
    let slots = catalog().blocks[index].slots;
    let params = (0..slots).map(|i| block.params.get(i).copied().unwrap_or(0));
    Message::new(
        cmd::MODULE_BASE + index as u8,
        words([block.on as u16, block.effect].into_iter().chain(params)),
    )
}

pub fn get_preset(slot: u8) -> Message {
    Message::new(cmd::GET_PRESET, [slot])
}

pub fn get_current() -> Message {
    Message::new(cmd::GET_CURRENT, [0])
}

#[derive(Debug, PartialEq, Eq)]
pub struct FactorySlot(pub u8);

impl std::fmt::Display for FactorySlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "P{:03} is a factory preset; only P151-P200 can be written",
            self.0
        )
    }
}

impl std::error::Error for FactorySlot {}

/// Stores a whole preset in flash. Factory slots are refused.
pub fn write_preset(preset: &Preset) -> Result<Message, FactorySlot> {
    if !USER_SLOTS.contains(&preset.slot) {
        return Err(FactorySlot(preset.slot));
    }
    Ok(Message::new(cmd::WRITE_PRESET, preset.to_bytes()))
}

/// Saves the pedal's working memory to `slot` under `name`.
pub fn save_current(slot: u8, name: &str) -> Result<Message, FactorySlot> {
    if !USER_SLOTS.contains(&slot) {
        return Err(FactorySlot(slot));
    }
    let mut data = vec![slot];
    data.extend(
        name.bytes()
            .filter(|b| (0x20..0x7f).contains(b))
            .chain(std::iter::repeat(0))
            .take(NAME_SIZE),
    );
    Ok(Message::new(cmd::SAVE_CURRENT, data))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A block was changed with the pedal's own knobs.
    BlockChanged {
        index: usize,
        block: Block,
    },
    /// A preset was selected on the pedal (or confirmed after a select).
    PresetSelected(u8),
    /// Working memory: the active preset's slot and its (possibly edited) sound.
    Current(Preset),
    Preset(Preset),
    WriteOk,
    /// The pedal's screen changed, see [`screen`].
    Screen(u8),
    Other(Message),
}

/// Pedal screens reported with [`Event::Screen`].
pub mod screen {
    pub const PRESET: u8 = 0x05;
    pub const TUNER: u8 = 0x12;
    pub const IR_TRANSFER: u8 = 0x19;
}

fn block_from_words(index: usize, data: &[u8]) -> Option<Block> {
    let w: Vec<u16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let slots = catalog().blocks.get(index)?.slots;
    (w.len() >= 2 + slots).then(|| Block {
        on: w[0] != 0,
        effect: w[1],
        params: w[2..2 + slots].to_vec(),
    })
}

impl Event {
    pub fn parse(m: Message) -> Self {
        match m.cmd {
            0x02..=0x0a => {
                let index = (m.cmd - 0x02) as usize;
                match block_from_words(index, &m.args) {
                    Some(block) => Event::BlockChanged { index, block },
                    None => Event::Other(m),
                }
            }
            0x16 if !m.args.is_empty() => Event::PresetSelected(m.args[0]),
            // Dump: slot, page, then the record without its name.
            0x30 if m.args.len() >= 2 + crate::preset::RECORD_SIZE - 1 - NAME_SIZE => {
                let mut record = vec![m.args[0]];
                record.extend_from_slice(&[b' '; NAME_SIZE]);
                record
                    .extend_from_slice(&m.args[2..2 + crate::preset::RECORD_SIZE - 1 - NAME_SIZE]);
                match Preset::from_bytes(&record) {
                    Ok(p) => Event::Current(p),
                    Err(_) => Event::Other(m),
                }
            }
            0x20 | 0x21 => match Preset::from_bytes(&m.args) {
                Ok(p) => Event::Preset(p),
                Err(_) => Event::Other(m),
            },
            0x43 => Event::WriteOk,
            0x34 if !m.args.is_empty() => Event::Screen(m.args[0]),
            _ => Event::Other(m),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_table_is_sorted_and_guards_the_dangerous_ones() {
        assert!(COMMANDS.windows(2).all(|w| w[0].last < w[1].cmd));
        for c in [0x8b, 0xba, 0xbb, 0xc2, 0xc4, 0xc5] {
            assert!(is_forbidden(c), "{c:02x}");
        }
        for c in [0x00, 0x84, 0xa1, 0xb5, 0xc3, 0xa8, 0xff] {
            assert!(!is_forbidden(c), "{c:02x}");
        }
        assert_eq!(command_info(0x86).unwrap().name, "SET_BLOCK");
    }

    #[test]
    fn docs_match_the_command_table() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/protocol.md");
        let doc = std::fs::read_to_string(path).unwrap_or_default();
        const START: &str = "<!-- commands:start -->\n";
        const END: &str = "<!-- commands:end -->";
        let (head, rest) = doc.split_once(START).expect("start marker");
        let (_, tail) = rest.split_once(END).expect("end marker");
        let fresh = format!("{head}{START}{}{END}{tail}", markdown());
        if std::env::var_os("DNAFX_UPDATE_DOCS").is_some() {
            std::fs::write(path, &fresh).unwrap();
        }
        assert!(
            doc == fresh,
            "docs/protocol.md is stale: run DNAFX_UPDATE_DOCS=1 cargo test -p dnafx"
        );
    }

    #[test]
    fn block_round_trips_through_live_edit_and_event() {
        let p = Preset::empty(151);
        let mut amp = p.blocks[2].clone();
        amp.on = true;
        amp.effect = 6;
        amp.params[0] = 77;
        let msg = set_block(2, &amp);
        assert_eq!(msg.cmd, 0x84);
        assert_eq!(msg.args.len(), (2 + 6) * 2);
        let event = Event::parse(Message::new(0x04, msg.args));
        assert_eq!(
            event,
            Event::BlockChanged {
                index: 2,
                block: amp
            }
        );
    }

    #[test]
    fn refuses_factory_slots() {
        assert_eq!(
            write_preset(&Preset::empty(150)).unwrap_err(),
            FactorySlot(150)
        );
        assert!(save_current(42, "x").is_err());
        let m = write_preset(&Preset::empty(151)).unwrap();
        assert_eq!((m.cmd, m.args.len()), (0xc3, 159));
        let s = save_current(200, "My Tone\u{e9}").unwrap();
        assert_eq!(s.args, [&[200u8][..], b"My Tone", &[0; 7]].concat());
    }

    #[test]
    fn parses_dump_and_selection() {
        let p = Preset::empty(160);
        let record = p.to_bytes();
        let mut dump = vec![160, 5];
        dump.extend_from_slice(&record[1 + NAME_SIZE..]);
        let Event::Current(cur) = Event::parse(Message::new(0x30, dump)) else {
            panic!("not a dump")
        };
        assert_eq!((cur.slot, &cur.blocks), (160, &p.blocks));
        assert_eq!(
            Event::parse(Message::new(0x16, [7])),
            Event::PresetSelected(7)
        );
        assert_eq!(
            Event::parse(Message::new(0x34, [screen::TUNER, 0])),
            Event::Screen(screen::TUNER)
        );
    }
}
