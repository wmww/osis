//! `proto/`: frames, Hello and one message of every kind on a fixed unit (spec/wire.md §11.1,
//! §11.2, §12). Generated.

use super::{case, generated_header};
use crate::file::VecFile;
use crate::hex;
use osis_proto::examples::{CHALLENGE, Fixture, TRANSPORT_KEY};
use osis_proto::{Hello, Msg, encode_frame, examples};

const SPEC: &str = "spec/wire.md §11.2";

pub fn messages() -> VecFile {
    let mut cases = Vec::new();
    let ping = Msg::Ping { id: 3, wall_ms: 1_700_000_000_000 }.encode();
    cases.push(case("frame", "spec/wire.md §11.1").with("body", hex(&ping)).with("frame", hex(&encode_frame(&ping))));
    let hello = Hello { versions: vec![1, 2], wall_ms: 1_700_000_000_000, challenge: [0x0c; 32] };
    assert_eq!(Hello::decode(&hello.encode()), Ok(hello.clone()));
    cases.push(
        case("hello", "spec/wire.md §11.1")
            .with("versions", "1,2")
            .with("wall-ms", "1700000000000")
            .with("challenge", hex(&hello.challenge))
            .with("hex", hex(&hello.encode())),
    );
    let f = Fixture::new(0x10);
    cases.push(
        case("fixture", "spec/wire.md §8, §11.2")
            .with("about", "the unit of the messages below: osis-proto examples::Fixture::new(0x10) (tid 10.., its writer's seed 11.., signing as 12.. through 13..); proofs are over the challenge and transport key below")
            .with("tid", hex(f.tid.as_bytes()))
            .with("unit", hex(&f.unit.0))
            .with("writer", hex(f.writer.by().actor.as_bytes()))
            .with("writer-key", f.writer.by().keys().iter().map(|k| hex(&k.0)).collect::<Vec<_>>().join(","))
            .with("challenge", hex(&CHALLENGE))
            .with("transport-key", hex(&TRANSPORT_KEY)),
    );
    for (name, m) in examples::messages() {
        let enc = m.encode();
        assert_eq!(Msg::decode(&enc), Ok(m.clone()));
        cases.push(case(name, SPEC).with("kind", m.kind().to_string()).with("hex", hex(&enc)));
    }
    VecFile { header: generated_header("proto", SPEC), cases }
}
