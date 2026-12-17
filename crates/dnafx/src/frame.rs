//! Wire format.
//!
//! The pedal speaks a byte stream split into 64-byte HID reports. Each report
//! starts with the number of stream bytes it carries (1..=63). On the stream,
//! messages are framed as:
//!
//! ```text
//! aa 55 | len: u16 LE | payload[len] (payload[0] = command) | crc: u16 BE
//! ```
//!
//! The checksum is CRC-16/GSM (poly 0x1021, init 0, xorout 0xffff) over the
//! length bytes and the payload.

pub const REPORT_SIZE: usize = 64;
const REPORT_DATA: usize = REPORT_SIZE - 1;
const MAGIC: [u8; 2] = [0xaa, 0x55];

pub fn crc16_gsm(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc ^ 0xffff
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub cmd: u8,
    pub args: Vec<u8>,
}

impl Message {
    pub fn new(cmd: u8, args: impl Into<Vec<u8>>) -> Self {
        Self {
            cmd,
            args: args.into(),
        }
    }

    /// Encodes the message as a framed stream (magic, length, payload, crc).
    pub fn encode(&self) -> Vec<u8> {
        let len = (1 + self.args.len()) as u16;
        let mut out = Vec::with_capacity(len as usize + 6);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&len.to_le_bytes());
        out.push(self.cmd);
        out.extend_from_slice(&self.args);
        let crc = crc16_gsm(&out[2..]);
        out.extend_from_slice(&crc.to_be_bytes());
        out
    }

    /// Splits the framed stream into 64-byte HID reports.
    pub fn to_reports(&self) -> Vec<[u8; REPORT_SIZE]> {
        stream_to_reports(&self.encode())
    }
}

pub fn stream_to_reports(stream: &[u8]) -> Vec<[u8; REPORT_SIZE]> {
    stream
        .chunks(REPORT_DATA)
        .map(|chunk| {
            let mut report = [0u8; REPORT_SIZE];
            report[0] = chunk.len() as u8;
            report[1..=chunk.len()].copy_from_slice(chunk);
            report
        })
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
pub enum Decoded {
    Message(Message),
    /// Framed message whose checksum does not match. Kept, not dropped: the
    /// pedal's own checksums are not verified to always be right.
    BadCrc(Message),
}

/// Reassembles HID reports into messages.
#[derive(Default)]
pub struct Decoder {
    buf: Vec<u8>,
}

impl Decoder {
    pub fn push_report(&mut self, report: &[u8]) {
        let Some((&n, data)) = report.split_first() else {
            return;
        };
        let n = (n as usize).min(data.len());
        self.buf.extend_from_slice(&data[..n]);
    }

    /// Returns the next complete message, skipping garbage before a magic.
    pub fn next_message(&mut self) -> Option<Decoded> {
        loop {
            let start = self.buf.windows(2).position(|w| w == MAGIC)?;
            self.buf.drain(..start);
            if self.buf.len() < 4 {
                return None;
            }
            let len = u16::from_le_bytes([self.buf[2], self.buf[3]]) as usize;
            if len == 0 {
                self.buf.drain(..2);
                continue;
            }
            let total = 4 + len + 2;
            if self.buf.len() < total {
                return None;
            }
            let frame: Vec<u8> = self.buf.drain(..total).collect();
            let msg = Message::new(frame[4], &frame[5..4 + len]);
            let crc = u16::from_be_bytes([frame[total - 2], frame[total - 1]]);
            return Some(if crc == crc16_gsm(&frame[2..4 + len]) {
                Decoded::Message(msg)
            } else {
                Decoded::BadCrc(msg)
            });
        }
    }

    pub fn pending(&self) -> usize {
        self.buf.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Messages captured from the official editor (via lminiero/dnafx-editor).
    #[test]
    fn encodes_known_requests() {
        let cases: [(u8, &[u8], &str); 6] = [
            (0x00, &[0x00], "aa550200000012 97"),
            (0x31, &[0x01], "aa550200310134 12"),
            (0xa0, &[0x01], "aa550200a0011f c8"),
            (0xc1, &[0x01], "aa550200c10127 d3"),
            (0x8c, &[0x01], "aa5502008c015c 43"),
            (0xb4, &[0x05, 0x00], "aa550300b40500cc e7"),
        ];
        for (cmd, args, hex) in cases {
            let want: Vec<u8> = hex
                .replace(' ', "")
                .as_bytes()
                .chunks(2)
                .map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap())
                .collect();
            assert_eq!(Message::new(cmd, args).encode(), want, "cmd {cmd:#04x}");
        }
    }

    #[test]
    fn round_trips_through_reports() {
        let big = Message::new(0xc3, (0..159u8).collect::<Vec<_>>());
        let small = Message::new(0x96, [7]);
        let mut dec = Decoder::default();
        dec.push_report(&[3, 0xde, 0xad, 0xbe]); // leading garbage
        for r in big.to_reports().iter().chain(small.to_reports().iter()) {
            dec.push_report(r);
        }
        assert_eq!(big.to_reports().len(), 3);
        assert_eq!(dec.next_message(), Some(Decoded::Message(big)));
        assert_eq!(dec.next_message(), Some(Decoded::Message(small)));
        assert_eq!(dec.next_message(), None);
    }

    #[test]
    fn flags_bad_crc() {
        let mut stream = Message::new(0x96, [1]).encode();
        *stream.last_mut().unwrap() ^= 1;
        let mut dec = Decoder::default();
        for r in stream_to_reports(&stream) {
            dec.push_report(&r);
        }
        assert!(matches!(dec.next_message(), Some(Decoded::BadCrc(_))));
    }
}
