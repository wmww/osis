//! `lan/`: a LAN answer's datagram (spec/sync-transport.md §4). Generated: transport key
//! `0d`, dialable key `0e`, the key answered `0f`, port 47381.

use super::{case, generated_header};
use crate::file::VecFile;
use crate::hex;
use osis_transport::lan::{Announce, tag};

const SPEC: &str = "spec/sync-transport.md §4";

pub fn announce() -> VecFile {
    let (dialable, to) = ([0x0e; 32], [0x0f; 32]);
    let a = Announce { key: [0x0d; 32], tag: tag(&dialable, &[0x0d; 32], &to), port: 47_381 };
    let datagram = a.encode();
    assert_eq!(Announce::decode(&datagram), Some(a));
    let cases = vec![case("announce", SPEC).with("key", hex(&a.key)).with("dialable", hex(&dialable)).with("to", hex(&to)).with("port", a.port.to_string()).with("datagram", hex(&datagram))];
    VecFile { header: generated_header("lan", SPEC), cases }
}
