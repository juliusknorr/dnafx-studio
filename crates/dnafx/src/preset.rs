//! Presets: the 159-byte wire record and the official editor's PHB (JSON) files.
//!
//! Record layout, all integers u16 little endian:
//!
//! ```text
//! slot: u8 | name: [u8; 14] (space padded) | 9 blocks | expression: [u16; 6]
//! block: on: u16 | effect: u16 | params: [u16; slots]
//! ```

use crate::catalog::{BlockDef, EffectDef, catalog};
use serde_json::{Map, Value, json};

pub const PRESET_COUNT: usize = 200;
pub const RECORD_SIZE: usize = 159;
pub const NAME_SIZE: usize = 14;
pub const EXP_NAMES: [&str; 6] = [
    "MODULE_CTRL",
    "PARA_CTRL",
    "FUN_SWITCH",
    "VOL_SWITCH",
    "VOL_MIN",
    "VOL_MAX",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub on: bool,
    pub effect: u16,
    pub params: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    /// Slot on the pedal, 1..=200.
    pub slot: u8,
    pub name: String,
    pub blocks: Vec<Block>,
    pub exp: [u16; 6],
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Size(usize),
    UnknownEffect { block: &'static str, effect: u16 },
    Phb(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Size(n) => write!(f, "preset record has {n} bytes, expected {RECORD_SIZE}"),
            Error::UnknownEffect { block, effect } => write!(f, "unknown {block} effect {effect}"),
            Error::Phb(e) => write!(f, "invalid PHB preset: {e}"),
        }
    }
}

impl std::error::Error for Error {}

fn block_name(i: usize) -> &'static str {
    [
        "FX/COMP", "DS/OD", "AMP", "CAB", "NS GATE", "EQ", "MOD", "DELAY", "REVERB",
    ][i]
}

impl Block {
    pub fn def(&self, index: usize) -> (&'static BlockDef, Option<&'static EffectDef>) {
        let b = &catalog().blocks[index];
        (b, b.effect(self.effect))
    }
}

impl Preset {
    /// What changed from `self` to `newer`, one human readable line per difference,
    /// e.g. "AMP GAIN: 50 → 40". Parameters of a block whose effect changed are not listed.
    pub fn diff(&self, newer: &Preset) -> Vec<String> {
        let mut out = Vec::new();
        if self.name.trim() != newer.name.trim() {
            out.push(format!(
                "Name: {} → {}",
                self.name.trim(),
                newer.name.trim()
            ));
        }
        for (i, (a, b)) in self.blocks.iter().zip(&newer.blocks).enumerate() {
            let (def, ea) = a.def(i);
            let eb = b.def(i).1;
            let effect_name =
                |e: Option<&EffectDef>, id: u16| e.map_or(format!("#{id}"), |e| e.name.clone());
            if a.on != b.on {
                let state = |on| if on { "on" } else { "off" };
                out.push(format!("{}: {} → {}", def.name, state(a.on), state(b.on)));
            }
            if a.effect != b.effect {
                out.push(format!(
                    "{}: {} → {}",
                    def.name,
                    effect_name(ea, a.effect),
                    effect_name(eb, b.effect)
                ));
                continue;
            }
            for p in eb.map_or(&[][..], |e| &e.params[..]) {
                let (x, y) = (a.params[p.slot], b.params[p.slot]);
                if x != y {
                    out.push(format!(
                        "{} {}: {} → {}",
                        def.name,
                        p.name,
                        p.format(x),
                        p.format(y)
                    ));
                }
            }
        }
        for (name, (x, y)) in EXP_NAMES.iter().zip(self.exp.iter().zip(&newer.exp)) {
            if x != y {
                out.push(format!("EXP {name}: {x} → {y}"));
            }
        }
        out
    }

    /// An all-off preset, parameters at zero (or their minimum when zero is out of range).
    pub fn empty(slot: u8) -> Self {
        let blocks = catalog()
            .blocks
            .iter()
            .map(|b| {
                let mut params = vec![0; b.slots];
                for p in &b.effects[0].params {
                    params[p.slot] = p.to_raw(0);
                }
                Block {
                    on: false,
                    effect: 0,
                    params,
                }
            })
            .collect();
        Self {
            slot,
            name: String::new(),
            blocks,
            exp: [0, 1, 0, 0, 0, 100],
        }
    }

    pub fn from_bytes(buf: &[u8]) -> Result<Self, Error> {
        if buf.len() != RECORD_SIZE {
            return Err(Error::Size(buf.len()));
        }
        let mut words = buf[1 + NAME_SIZE..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|w| u16::from_le_bytes(*w));
        let mut blocks = Vec::with_capacity(9);
        for (i, def) in catalog().blocks.iter().enumerate() {
            let on = words.next().unwrap_or(0) != 0;
            let effect = words.next().unwrap_or(0);
            if def.effect(effect).is_none() {
                return Err(Error::UnknownEffect {
                    block: block_name(i),
                    effect,
                });
            }
            let params = words.by_ref().take(def.slots).collect();
            blocks.push(Block { on, effect, params });
        }
        let mut exp = [0u16; 6];
        for e in &mut exp {
            *e = words.next().unwrap_or(0);
        }
        let name = String::from_utf8_lossy(&buf[1..=NAME_SIZE])
            .trim_end_matches([' ', '\0'])
            .to_string();
        Ok(Self {
            slot: buf[0],
            name,
            blocks,
            exp,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(RECORD_SIZE);
        out.push(self.slot);
        let mut name = [b' '; NAME_SIZE];
        for (d, s) in name.iter_mut().zip(self.name.bytes().filter(u8::is_ascii)) {
            *d = s;
        }
        out.extend_from_slice(&name);
        let mut put = |v: u16| out.extend_from_slice(&v.to_le_bytes());
        for (b, def) in self.blocks.iter().zip(&catalog().blocks) {
            put(b.on as u16);
            put(b.effect);
            for i in 0..def.slots {
                put(b.params.get(i).copied().unwrap_or(0));
            }
        }
        for e in self.exp {
            put(e);
        }
        out
    }

    /// Exports to the official editor's PHB format. PHB only keeps the
    /// parameters of the selected effect, so unused slots are lost.
    pub fn to_phb(&self) -> Value {
        let mut modules = Map::new();
        for (i, b) in self.blocks.iter().enumerate() {
            let mut data = Map::new();
            if let (_, Some(effect)) = b.def(i) {
                for p in &effect.params {
                    data.insert(
                        phb_key(&p.name).into(),
                        json!(b.params.get(p.slot).copied().unwrap_or(0)),
                    );
                }
            }
            modules.insert(
                block_name(i).into(),
                json!({ "SWITCH": b.on as u8, "TYPE": b.effect, "Data": data }),
            );
        }
        let exp: Map<String, Value> = EXP_NAMES
            .iter()
            .zip(self.exp)
            .map(|(k, v)| (k.to_string(), json!(v)))
            .collect();
        json!({
            "fileInfo": {
                "app": "HB100 Edit",
                "app_version": "V1.1.0",
                "device": "MOOER HB100",
                "device_version": "V1.1.0",
                "preset_name": self.name,
                "schema": "HB100 Preset",
            },
            "effectModule": modules,
            "Exp": exp,
        })
    }

    /// Imports a PHB file on top of `base`, which provides the values PHB
    /// does not carry (slot, unused parameter slots).
    pub fn from_phb(phb: &Value, base: &Preset) -> Result<Self, Error> {
        let err = |m: &str| Error::Phb(m.to_string());
        let mut p = base.clone();
        if let Some(name) = phb.pointer("/fileInfo/preset_name").and_then(Value::as_str) {
            p.name = name.trim().to_string();
        }
        let modules = phb
            .get("effectModule")
            .and_then(Value::as_object)
            .ok_or_else(|| err("no effectModule"))?;
        for (i, (b, def)) in p.blocks.iter_mut().zip(&catalog().blocks).enumerate() {
            let m = modules
                .get(block_name(i))
                .ok_or_else(|| err(block_name(i)))?;
            b.on = m.get("SWITCH").and_then(Value::as_u64).unwrap_or(0) != 0;
            b.effect = m.get("TYPE").and_then(Value::as_u64).unwrap_or(0) as u16;
            let effect = def.effect(b.effect).ok_or(Error::UnknownEffect {
                block: block_name(i),
                effect: b.effect,
            })?;
            b.params.resize(def.slots, 0);
            for param in &effect.params {
                if let Some(v) = m
                    .pointer(&format!("/Data/{}", phb_key(&param.name)))
                    .and_then(Value::as_u64)
                {
                    b.params[param.slot] = v as u16;
                }
            }
        }
        if let Some(exp) = phb.get("Exp") {
            for (k, v) in EXP_NAMES.iter().zip(p.exp.iter_mut()) {
                if let Some(x) = exp.get(*k).and_then(Value::as_u64) {
                    *v = x as u16;
                }
            }
        }
        Ok(p)
    }
}

/// The official editor spells CENTER as "CEBTER" in PHB files.
fn phb_key(param: &str) -> &str {
    if param == "CENTER" { "CEBTER" } else { param }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn factory_001() -> Vec<u8> {
        include_str!("../tests/data/factory-001.hex")
            .split_whitespace()
            .map(|h| u8::from_str_radix(h, 16).unwrap())
            .collect()
    }

    #[test]
    fn diff_lists_changes_in_plain_words() {
        let a = Preset::from_bytes(&factory_001()).unwrap();
        assert!(a.diff(&a).is_empty());
        let mut b = a.clone();
        b.name = "Renamed".into();
        let gain = b.blocks[2]
            .def(2)
            .1
            .unwrap()
            .params
            .iter()
            .find(|p| p.name == "GAIN")
            .unwrap();
        let before = gain.format(b.blocks[2].params[gain.slot]);
        b.blocks[2].params[gain.slot] =
            gain.to_raw(gain.to_display(b.blocks[2].params[gain.slot]) + 1);
        b.blocks[8].on = !b.blocks[8].on;
        b.blocks[6].effect += 1;
        b.blocks[6].params[0] += 1;
        let after = gain.format(b.blocks[2].params[gain.slot]);
        let d = a.diff(&b);
        assert_eq!(d[0], format!("Name: {} → Renamed", a.name.trim()));
        assert!(
            d.contains(&format!("AMP GAIN: {before} → {after}")),
            "{d:?}"
        );
        assert!(d.iter().any(|l| l.starts_with("REVERB: o")), "{d:?}");
        assert_eq!(
            d.iter().filter(|l| l.starts_with("MOD")).count(),
            1,
            "params of a swapped effect are skipped: {d:?}"
        );
    }

    #[test]
    fn decodes_factory_preset() {
        let p = Preset::from_bytes(&factory_001()).unwrap();
        assert_eq!((p.slot, p.name.as_str()), (1, "US Clean"));
        let amp = &p.blocks[2];
        let (_, effect) = amp.def(2);
        assert!(amp.on);
        assert_eq!(effect.unwrap().name, "65 US DX");
        let eq = &p.blocks[5];
        assert_eq!(
            &eq.params[6..],
            &[100, 600, 1250],
            "custom EQ frequencies kept in unused slots"
        );
    }

    #[test]
    fn bytes_round_trip() {
        let raw = factory_001();
        assert_eq!(Preset::from_bytes(&raw).unwrap().to_bytes(), raw);
    }

    #[test]
    fn phb_round_trip_keeps_used_params() {
        let p = Preset::from_bytes(&factory_001()).unwrap();
        let phb = p.to_phb();
        assert_eq!(
            phb.pointer("/effectModule/CAB/Data/CEBTER"),
            Some(&json!(p.blocks[3].params[2]))
        );
        let back = Preset::from_phb(&phb, &p).unwrap();
        assert_eq!(back, p);
        let fresh = Preset::from_phb(&phb, &Preset::empty(9)).unwrap();
        assert_eq!(fresh.blocks[2], p.blocks[2]);
        assert_eq!(fresh.slot, 9);
    }

    #[test]
    fn rejects_bad_records() {
        assert_eq!(Preset::from_bytes(&[0; 10]), Err(Error::Size(10)));
        let mut raw = factory_001();
        raw[17] = 0xff; // FX/COMP effect id
        assert!(matches!(
            Preset::from_bytes(&raw),
            Err(Error::UnknownEffect { .. })
        ));
    }
}
