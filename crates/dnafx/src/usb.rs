//! HID transport. The pedal shows up as STMicroelectronics 0483:5703.

use crate::frame::{Decoded, Decoder, Message, REPORT_SIZE};
use hidapi::{HidApi, HidDevice};
use std::time::{Duration, Instant};

pub const VENDOR_ID: u16 = 0x0483;
pub const PRODUCT_ID: u16 = 0x5703;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    NotFound,
    Hid(hidapi::HidError),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotFound => write!(f, "no DNAfx GiT pedal found on USB"),
            Error::Hid(e) => write!(f, "USB HID error: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<hidapi::HidError> for Error {
    fn from(e: hidapi::HidError) -> Self {
        Error::Hid(e)
    }
}

pub struct Pedal {
    dev: HidDevice,
    pub product: String,
    decoder: Decoder,
}

impl Pedal {
    pub fn open() -> Result<Self> {
        let api = HidApi::new()?;
        let info = api
            .device_list()
            .find(|d| d.vendor_id() == VENDOR_ID && d.product_id() == PRODUCT_ID)
            .ok_or(Error::NotFound)?;
        let product = info.product_string().unwrap_or("DNAfx GiT").to_string();
        let dev = info.open_device(&api)?;
        Ok(Self {
            dev,
            product,
            decoder: Decoder::default(),
        })
    }

    pub fn write_report(&self, report: &[u8; REPORT_SIZE]) -> Result<()> {
        // hidapi wants the report id first; the pedal uses none (0).
        let mut buf = [0u8; REPORT_SIZE + 1];
        buf[1..].copy_from_slice(report);
        self.dev.write(&buf)?;
        Ok(())
    }

    pub fn send(&self, msg: &Message) -> Result<()> {
        for r in msg.to_reports() {
            self.write_report(&r)?;
        }
        Ok(())
    }

    /// Reads one raw report, or None after `timeout`.
    pub fn read_report(&self, timeout: Duration) -> Result<Option<Vec<u8>>> {
        let mut buf = [0u8; REPORT_SIZE];
        let n = self
            .dev
            .read_timeout(&mut buf, timeout.as_millis() as i32)?;
        Ok((n > 0).then(|| buf[..n].to_vec()))
    }

    /// Collects messages until the pedal stays quiet for `idle`.
    pub fn collect(
        &mut self,
        idle: Duration,
        mut on_raw: impl FnMut(&[u8]),
    ) -> Result<Vec<Decoded>> {
        let mut out = Vec::new();
        let mut last = Instant::now();
        while last.elapsed() < idle {
            if let Some(r) = self.read_report(Duration::from_millis(20))? {
                on_raw(&r);
                self.decoder.push_report(&r);
                while let Some(m) = self.decoder.next_message() {
                    out.push(m);
                }
                last = Instant::now();
            }
        }
        Ok(out)
    }

    pub fn request(&mut self, msg: &Message, idle: Duration) -> Result<Vec<Decoded>> {
        self.send(msg)?;
        self.collect(idle, |_| {})
    }
}

/// Known requests. A reply uses the request's command with the top bit cleared.
pub mod cmd {
    /// -> 200 x 0x20 (preset record) + 0x32 (unknown, 10 bytes)
    pub const GET_PRESETS: u8 = 0xa0;
    /// -> 0x41: 20 x 16-byte names of the user amp/cab slots
    pub const GET_USER_SLOTS: u8 = 0xc1;
    /// -> 0x0c: 6 bytes, meaning unknown yet
    pub const GET_STATE: u8 = 0x8c;
    pub const SELECT_PRESET: u8 = 0x96;
    /// No args -> 0x01: model name and firmware versions
    pub const IDENTIFY: u8 = 0x00;
}

/// Sent by the official editor before its first request.
const WAKE: [u8; 7] = [0x06, 0xab, 0x5b, 0x00, 0x00, 0xff, 0xff];

#[derive(Debug, Clone)]
pub struct Identity {
    /// e.g. "DNAfx_GiT_Core". The USB product string can differ from this.
    pub model: String,
    pub versions: Vec<String>,
}

impl Identity {
    /// Reply layout: model (32 bytes, NUL padded), then NUL-separated strings.
    pub fn parse(args: &[u8]) -> Self {
        let text = |b: &[u8]| {
            String::from_utf8_lossy(b)
                .trim_end_matches('\0')
                .to_string()
        };
        let model = text(&args[..args.len().min(32)]);
        let versions = args
            .get(32..)
            .unwrap_or_default()
            .split(|&b| b == 0)
            .filter(|s| s.len() > 1)
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect();
        Self { model, versions }
    }
}

pub struct Snapshot {
    pub presets: Vec<crate::preset::Preset>,
    /// Raw replies kept for full-fidelity backups.
    pub raw: Vec<Message>,
}

fn messages(decoded: Vec<Decoded>) -> Vec<Message> {
    decoded
        .into_iter()
        .map(|d| match d {
            Decoded::Message(m) | Decoded::BadCrc(m) => m,
        })
        .collect()
}

impl Pedal {
    pub fn identify(&mut self) -> Result<Option<Identity>> {
        let mut wake = [0u8; REPORT_SIZE];
        wake[..WAKE.len()].copy_from_slice(&WAKE);
        self.write_report(&wake)?;
        let raw =
            messages(self.request(&Message::new(cmd::IDENTIFY, []), Duration::from_millis(200))?);
        Ok(raw
            .iter()
            .find(|m| m.cmd == 0x01)
            .map(|m| Identity::parse(&m.args)))
    }

    pub fn read_presets(&mut self) -> Result<Snapshot> {
        let raw = messages(self.request(
            &Message::new(cmd::GET_PRESETS, [1]),
            Duration::from_millis(300),
        )?);
        let presets = raw
            .iter()
            .filter(|m| m.cmd == cmd::GET_PRESETS & 0x7f)
            .filter_map(|m| crate::preset::Preset::from_bytes(&m.args).ok())
            .collect();
        Ok(Snapshot { presets, raw })
    }

    /// Names of the 20 user slots (custom IRs), "EMPTY" when unused.
    pub fn read_user_slots(&mut self) -> Result<Vec<String>> {
        let raw = messages(self.request(
            &Message::new(cmd::GET_USER_SLOTS, [1]),
            Duration::from_millis(200),
        )?);
        Ok(raw
            .iter()
            .filter(|m| m.cmd == cmd::GET_USER_SLOTS & 0x7f)
            .flat_map(|m| m.args.chunks(16))
            .map(|n| {
                String::from_utf8_lossy(n)
                    .trim_end_matches('\0')
                    .trim()
                    .to_string()
            })
            .collect())
    }

    /// Switches the active preset (1..=200).
    pub fn select_preset(&self, slot: u8) -> Result<()> {
        self.send(&Message::new(cmd::SELECT_PRESET, [slot]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_identity_reply() {
        // Captured from a DNAfx GiT Core.
        let mut args = b"DNAfx_GiT_Core".to_vec();
        args.resize(32, 0);
        args.extend_from_slice(b"V1.0.0\0V1.0.0\0V1.0.3\0A\0V1.0.0\0");
        let id = Identity::parse(&args);
        assert_eq!(id.model, "DNAfx_GiT_Core");
        assert_eq!(id.versions, ["V1.0.0", "V1.0.0", "V1.0.3", "V1.0.0"]);
    }
}
