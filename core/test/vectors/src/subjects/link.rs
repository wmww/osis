//! `link/`: links (spec/wire.md §10). Generated: canonical bytes and text
//! forms, with and without peers, an end date, single use.

use super::{case, generated_header, s32};
use crate::file::VecFile;
use crate::hex;
use osis_base::{Tid, encode};
use osis_blob::{DialHint, ShareLink};

const SPEC: &str = "spec/wire.md §10";

pub fn links() -> VecFile {
    let link = ShareLink {
        seed: s32(0x03),
        target: Tid::from_bytes([0x01; 24]),
        k: Tid::from_bytes([0x02; 24]),
        peers: vec![DialHint { dialable: [0x07; 32], urls: vec!["quic://relay.example:4040".into()] }],
        until: None,
        single_use: false,
    };
    let mut bare = link.clone();
    bare.peers.clear();
    let mut once = bare.clone();
    once.single_use = true;
    let mut ends = bare.clone();
    ends.until = Some(osis_base::Time(1_800_000_000_000));
    let mut cases = Vec::new();
    for (name, l) in [("link with a peer", &link), ("link without peers", &bare), ("single-use link", &once), ("link with an end date", &ends)] {
        let t = l.to_text().unwrap();
        assert_eq!(&ShareLink::from_text(&t).unwrap(), l);
        cases.push(case(name, SPEC).with("bytes", hex(&encode(&l.to_value().unwrap()))).with("text", t));
    }
    VecFile { header: generated_header("link", SPEC), cases }
}
