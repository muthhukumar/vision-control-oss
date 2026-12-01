//! Wire protocol between the phone app and the desktop. See docs/protocol.md.
//!
//! Control messages are JSON text frames tagged by `type`. Video frames are binary:
//! `"MU"`, version (u8), flags (u8, bit 0 = mirrored), capture time (i64 BE, phone ms), JPEG bytes.

use serde::{Deserialize, Serialize};

pub const PORT: u16 = 47821;
pub const SERVICE_TYPE: &str = "_mudra._tcp.local.";
pub const VERSION: u32 = 1;

const MAGIC: &[u8; 2] = b"MU";
const HEADER_LEN: usize = 12;
const FLAG_MIRRORED: u8 = 1;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromPhone {
    Hello { v: u32, device_id: String, name: String, token: Option<String> },
    Pair { code: String },
    Pong { t: i64, tp: i64 },
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToPhone {
    Welcome { desktop_id: String, desktop_name: String },
    NeedPair { desktop_name: String },
    Paired { token: String, desktop_id: String, desktop_name: String },
    PairFailed { attempts_left: u32 },
    Stream { width: u32, height: u32, fps: u32, quality: u32 },
    Pause,
    Ping { t: i64 },
    Error { message: String },
}

pub struct FrameHeader {
    pub mirrored: bool,
    pub captured_ms: i64,
}

pub fn parse_frame(b: &[u8]) -> Option<(FrameHeader, &[u8])> {
    if b.len() <= HEADER_LEN || &b[0..2] != MAGIC || b[2] != VERSION as u8 {
        return None;
    }
    let captured_ms = i64::from_be_bytes(b[4..12].try_into().ok()?);
    Some((FrameHeader { mirrored: b[3] & FLAG_MIRRORED != 0, captured_ms }, &b[HEADER_LEN..]))
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_frame_header() {
        let mut b = vec![b'M', b'U', 1, 1];
        b.extend_from_slice(&1234i64.to_be_bytes());
        b.extend_from_slice(&[0xff, 0xd8]);
        let (h, jpeg) = parse_frame(&b).unwrap();
        assert!(h.mirrored);
        assert_eq!(h.captured_ms, 1234);
        assert_eq!(jpeg, &[0xff, 0xd8]);
    }

    #[test]
    fn rejects_bad_magic() {
        assert!(parse_frame(&[0u8; 20]).is_none());
    }

    #[test]
    fn decodes_hello() {
        let m: FromPhone =
            serde_json::from_str(r#"{"type":"hello","v":1,"device_id":"a","name":"Pixel","token":null}"#).unwrap();
        assert!(matches!(m, FromPhone::Hello { .. }));
    }
}
