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
    pub const GET_USER_SLOTS: u8 = 0xc1;
    pub const WRITE_PRESET: u8 = 0xc3;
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
    Other(Message),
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
            _ => Event::Other(m),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }
}
