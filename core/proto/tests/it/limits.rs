//! Decoder limits (spec/wire.md §12; spec/sync.md §2 Bounded input: no peer input causes unbounded
//! allocation): what a peer's bytes can make a decoder build is bounded by those bytes and the
//! caps, and a claim of more is refused before anything is built. Checked by sizes: the workspace
//! forbids the unsafe code a counting allocator needs.

use osis_base::{Value, cbor};
use osis_proto::limits::MAX_MESSAGE;
use osis_proto::{Error, FrameDecoder, Msg};

// spec/wire.md §11.1, §12 (frame `MAX_MESSAGE`): a length prefix claiming a whole frame buffers
// only the bytes that came; one claiming more is refused before its body
#[test]
fn a_claimed_frame_length_allocates_nothing() {
    let mut d = FrameDecoder::new();
    d.push(&(MAX_MESSAGE as u32).to_be_bytes());
    d.push(&[0x80; 100]);
    assert_eq!(d.next_frame(), Ok(None));
    assert_eq!(d.pending(), 104);
    let mut d = FrameDecoder::new();
    d.push(&(MAX_MESSAGE as u32 + 1).to_be_bytes());
    assert!(d.next_frame().is_err());
}

// spec/wire.md §12 (no array or map longer than the bytes that remain): a head claiming 2^32
// items in a few bytes is refused, not allocated
#[test]
fn a_claimed_list_length_is_refused() {
    for head in [vec![0x9a, 0xff, 0xff, 0xff, 0xff], vec![0x9b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]] {
        let mut body = vec![0x84, 0x14, 0x01];
        body.extend(head);
        assert!(matches!(Msg::decode(&body).unwrap_err().error, Error::Cbor(_)));
    }
}

// spec/wire.md §12 (CBOR nesting at most 512 deep; values inside it at most `MAX_VALUE_DEPTH`):
// nesting past 512 is refused by the CBOR reader; a Call argument past 64 by the message
#[test]
fn nesting_bounds() {
    let nest = |n: usize| (0..n).fold(Value::uint(0), |v, _| Value::List(vec![v]));
    let call = |arg: Value| cbor::encode(&Value::List(vec![Value::uint(25), Value::uint(1), Value::uint(16_384), Value::uint(1), Value::List(vec![arg])]));
    assert!(Msg::decode(&call(nest(64))).is_ok());
    assert_eq!(Msg::decode(&call(nest(65))).unwrap_err().error, Error::Malformed("value too deep"));
    assert!(matches!(Msg::decode(&call(nest(600))).unwrap_err().error, Error::Cbor(_)));
}
