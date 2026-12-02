//! Frames over an ordered byte stream (spec/wire.md §11.1): 4-byte big-endian length
//! `1..=MAX_MESSAGE`, then one canonical CBOR item.

use crate::Error;
use osis_base::format::MAX_MESSAGE;

/// Frames `body` (one encoded CBOR item). The caller keeps bodies within `MAX_MESSAGE`.
pub fn encode_frame(body: &[u8]) -> Vec<u8> {
    debug_assert!(!body.is_empty() && body.len() <= MAX_MESSAGE);
    let mut out = Vec::with_capacity(body.len() + 4);
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(body);
    out
}

/// The largest Hello body: the frame's `MAX_HELLO_FRAME` less its length (spec/wire.md §11.1).
pub const MAX_HELLO_BODY: usize = crate::limits::MAX_HELLO_FRAME - 4;

/// Incremental frame splitter. Holds at most one frame plus the last pushed chunk.
#[derive(Clone, Debug)]
pub struct FrameDecoder {
    buf: Vec<u8>,
    /// Bytes of `buf` already handed out.
    start: usize,
    failed: Option<u64>,
    /// Largest frame body accepted.
    max: usize,
}

impl Default for FrameDecoder {
    fn default() -> FrameDecoder {
        FrameDecoder { buf: Vec::new(), start: 0, failed: None, max: MAX_MESSAGE }
    }
}

impl FrameDecoder {
    pub fn new() -> FrameDecoder {
        FrameDecoder::default()
    }

    /// Accepts frame bodies up to `max` (at most `MAX_MESSAGE`) from now on: a peer's first
    /// frame is its Hello (`MAX_HELLO_BODY`).
    pub fn set_max(&mut self, max: usize) {
        self.max = max.min(MAX_MESSAGE);
    }

    /// Appends received stream bytes.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// The next complete frame body, `None` while incomplete. After an error frame boundaries
    /// are lost and every later call repeats it.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, Error> {
        if let Some(n) = self.failed {
            return Err(Error::FrameLength(n));
        }
        let rest = self.buf.get(self.start..).unwrap_or(&[]);
        let Some(head) = rest.first_chunk::<4>() else { return Ok(None) };
        let len = u32::from_be_bytes(*head) as usize;
        if len == 0 || len > self.max {
            self.failed = Some(len as u64);
            return Err(Error::FrameLength(len as u64));
        }
        let Some(body) = rest.get(4..4 + len) else { return Ok(None) };
        let body = body.to_vec();
        self.start += 4 + len;
        // Once half is handed out, drop it and shrink: the capacity stays within about four
        // times `pending`, what a connection is charged (a large frame followed by one byte
        // holds no frame-sized buffer). Each drop moves at most the bytes it frees: linear.
        if self.start >= self.buf.len() / 2 {
            self.buf.drain(..self.start);
            self.start = 0;
            self.buf.shrink_to(2 * self.buf.len());
        }
        Ok(Some(body))
    }

    /// The body of the frame still arriving, as far as it came (after `next_frame` returned none).
    pub fn partial(&self) -> Option<&[u8]> {
        self.buf.get(self.start..).and_then(|r| r.get(4..))
    }

    /// Buffered bytes not yet returned.
    pub fn pending(&self) -> usize {
        self.buf.len() - self.start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec/wire.md §11.1: length prefix big-endian, frames split across pushes
    #[test]
    fn split_and_rejoin() {
        let mut d = FrameDecoder::new();
        let a = encode_frame(&[0x80]);
        let b = encode_frame(&[0x82, 1, 2]);
        assert_eq!(a, [0, 0, 0, 1, 0x80]);
        let all = [a, b].concat();
        for chunk in all.chunks(2) {
            d.push(chunk);
        }
        assert_eq!(d.next_frame(), Ok(Some(vec![0x80])));
        assert_eq!(d.next_frame(), Ok(Some(vec![0x82, 1, 2])));
        assert_eq!(d.next_frame(), Ok(None));
        assert_eq!(d.pending(), 0);
    }

    // spec/wire.md §11.1 (Hello: at most 16 versions, so a small first frame), spec/sync-hostile.md §1:
    // no unbounded allocation; a declared length above the cap fails before any body arrives
    #[test]
    fn capped_first_frame() {
        let mut d = FrameDecoder::new();
        d.set_max(MAX_HELLO_BODY);
        d.push(&((MAX_HELLO_BODY + 1) as u32).to_be_bytes());
        assert!(d.next_frame().is_err());
        let mut d = FrameDecoder::new();
        d.set_max(MAX_HELLO_BODY);
        d.push(&encode_frame(&[0x80; MAX_HELLO_BODY]));
        assert_eq!(d.next_frame().map(|f| f.map(|b| b.len())), Ok(Some(MAX_HELLO_BODY)));
    }

    // spec/sync-hostile.md §1 (no peer input causes unbounded allocation): once a large frame is
    // handed out the decoder holds no frame-sized buffer, whether the input ended with it or with
    // the start of a small next frame (a connection is charged only `pending`)
    #[test]
    fn large_frame_buffer_released() {
        let big = encode_frame(&vec![0x40; 1 << 20]);
        let mut d = FrameDecoder::new();
        for chunk in big.chunks(64 * 1024) {
            d.push(chunk);
        }
        assert_eq!(d.next_frame().map(|f| f.map(|b| b.len())), Ok(Some(1 << 20)));
        assert_eq!(d.pending(), 0);
        assert!(d.buf.capacity() == 0, "{}", d.buf.capacity());
        for chunk in big.chunks(64 * 1024) {
            d.push(chunk);
        }
        d.push(&[0, 0]);
        assert!(d.next_frame().is_ok_and(|f| f.is_some()));
        assert_eq!(d.pending(), 2);
        assert!(d.buf.capacity() < 64, "{}", d.buf.capacity());
    }

    // spec/wire.md §11.1: 1 <= len <= MAX_MESSAGE
    #[test]
    fn bad_lengths() {
        let mut d = FrameDecoder::new();
        d.push(&[0, 0, 0, 0]);
        assert_eq!(d.next_frame(), Err(Error::FrameLength(0)));
        assert_eq!(d.next_frame(), Err(Error::FrameLength(0)));
        let mut d = FrameDecoder::new();
        d.push(&((MAX_MESSAGE + 1) as u32).to_be_bytes());
        assert!(d.next_frame().is_err());
        let mut d = FrameDecoder::new();
        d.push(&(MAX_MESSAGE as u32).to_be_bytes());
        assert_eq!(d.next_frame(), Ok(None));
    }
}
