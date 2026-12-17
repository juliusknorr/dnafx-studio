//! Backup files: every raw reply of a full read, so nothing the pedal sent is lost.

use crate::frame::Message;
use crate::preset::{PRESET_COUNT, Preset};
use serde_json::{Value, json};

pub const FORMAT: &str = "dnafx-backup-1";

fn hex(b: &[u8]) -> String {
    b.iter()
        .map(|x| format!("{x:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn to_json(product: &str, user_slots: &[String], replies: &[Message]) -> Value {
    let replies: Vec<_> = replies
        .iter()
        .map(|m| json!({ "cmd": m.cmd, "args": hex(&m.args) }))
        .collect();
    json!({ "format": FORMAT, "product": product, "user_slots": user_slots, "replies": replies })
}

/// Reads the presets back from a backup file.
pub fn presets(doc: &Value) -> Result<Vec<Preset>, String> {
    if doc.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(format!("not a {FORMAT} file"));
    }
    let mut out = Vec::new();
    for r in doc
        .get("replies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if r.get("cmd").and_then(Value::as_u64) != Some(0x20) {
            continue;
        }
        let args = r.get("args").and_then(Value::as_str).unwrap_or("");
        let bytes = args
            .split_whitespace()
            .map(|h| u8::from_str_radix(h, 16).map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        out.push(Preset::from_bytes(&bytes).map_err(|e| e.to_string())?);
    }
    if out.len() != PRESET_COUNT {
        return Err(format!(
            "backup has {} presets, expected {PRESET_COUNT}",
            out.len()
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_presets() {
        let replies: Vec<Message> = (1..=200u8)
            .map(|slot| Message::new(0x20, Preset::empty(slot).to_bytes()))
            .chain([Message::new(0x32, [9, 0])])
            .collect();
        let doc = to_json("test", &[], &replies);
        let back = presets(&doc).unwrap();
        assert_eq!(back.len(), 200);
        assert_eq!(back[41], Preset::empty(42));
        assert!(presets(&json!({ "format": "other" })).is_err());
    }
}
