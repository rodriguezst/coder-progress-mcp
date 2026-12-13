//! Single unary call on a fresh yamux stream. Both messages fit in the initial
//! 256 KiB window. No multiplexing, manifest access or persistent agent session.
use crate::Progress;
use prost::{Message, encoding::encode_varint};

// coder/coder agent/proto/agent.proto, Agent API 2.9.
#[derive(Message)]
struct UpdateAppStatusRequest {
    #[prost(string, tag = "1")]
    slug: String,
    #[prost(int32, tag = "2")]
    state: i32,
    #[prost(string, tag = "3")]
    message: String,
    #[prost(string, tag = "4")]
    uri: String,
}

pub fn request(slug: String, progress: Progress) -> Vec<u8> {
    let body = UpdateAppStatusRequest {
        slug,
        state: progress.state as i32,
        message: progress.message,
        uri: progress.uri.unwrap_or_default(),
    }
    .encode_to_vec();
    // yamux v0 DATA with SYN, client stream 1, big-endian payload length.
    let mut out = vec![0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0];
    // storj.io/drpc/drpcwire: complete frames on stream 1, increasing message IDs.
    for (kind, id, data) in [
        (1, 1, b"/coder.agent.v2.Agent/UpdateAppStatus".as_slice()),
        (2, 2, body.as_slice()),
        (6, 3, &[][..]), // CloseSend
    ] {
        out.extend_from_slice(&[(kind << 1) | 1, 1, id]);
        encode_varint(data.len() as u64, &mut out);
        out.extend_from_slice(data);
    }
    let size = (out.len() - 12) as u32;
    out[8..12].copy_from_slice(&size.to_be_bytes());
    out
}

#[derive(Default)]
pub struct Response {
    pending: Vec<u8>,
    reply: Vec<u8>,
}

impl Response {
    // WebSocket boundaries need not match yamux or dRPC frame boundaries.
    pub fn accept(&mut self, data: &[u8]) -> Result<bool, &'static str> {
        const INVALID: &str = "Unexpected Coder RPC response.";
        self.pending.extend_from_slice(data);
        while self.pending.len() >= 12 {
            let header = &self.pending[..12];
            let flags = u16::from_be_bytes([header[2], header[3]]);
            if header[0] != 0 || header[4..8] != [0, 0, 0, 1] || flags & !6 != 0 {
                return Err(INVALID);
            }
            let size = match header[1] {
                0 => u32::from_be_bytes(header[8..12].try_into().unwrap()) as usize,
                1 => 0, // WINDOW_UPDATE carries a delta, no body.
                _ => return Err(INVALID),
            };
            if size > 65536 {
                return Err(INVALID);
            }
            if self.pending.len() < 12 + size {
                break;
            }
            self.reply.extend_from_slice(&self.pending[12..12 + size]);
            self.pending.drain(..12 + size);
            // UpdateAppStatusResponse is empty. Require a completed Message,
            // stream 1, message 1, length 0. Never surface server error payloads.
            const ACK: &[u8] = &[5, 1, 1, 0];
            if self.reply.starts_with(ACK) {
                return Ok(true);
            }
            if self.reply.first() == Some(&7) {
                return Err(
                    "Coder rejected UpdateAppStatus. Check the app slug and agent configuration.",
                );
            }
            if !ACK.starts_with(&self.reply) || flags & 4 != 0 {
                return Err(INVALID);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_uri_is_field_four() {
        let encode = |uri| {
            request(
                "app".into(),
                Progress {
                    state: crate::State::Complete,
                    message: "done".into(),
                    uri,
                },
            )
        };
        let plain = encode(None);
        let linked = encode(Some("https://example.org".into()));
        // Protobuf field 4 (length-delimited), followed by dRPC CloseSend.
        assert!(linked.ends_with(b"\x22\x13https://example.org\x0d\x01\x03\x00"));
        assert_eq!(linked.len(), plain.len() + 21);
    }

    #[test]
    fn fragmented_reply() {
        let mut r = Response::default();
        for b in [
            0, 1, 0, 2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 2, 5, 1, 0, 0, 0,
            0, 0, 0, 0, 1, 0, 0, 0, 2, 1,
        ] {
            assert!(!r.accept(&[b]).unwrap());
        }
        assert!(r.accept(&[0]).unwrap());
    }
    #[test]
    fn error_or_close_is_not_success() {
        for kind in [7, 11, 13] {
            assert!(
                Response::default()
                    .accept(&[0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 4, kind, 1, 1, 0])
                    .is_err()
            );
        }
    }
}
