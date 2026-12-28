//! `seal/`: hybrid sealed payloads, the seals of a read key in each form, history entries (spec/crypto.md
//! §1, spec/keys.md §3, §7, spec/wire.md §7). Generated. Randomness a seal draws is listed in draw
//! order: per layer `ephemeral` (X25519 private key), then `mlkem-m`.

use super::{FixedRng, case, generated_header, s32};
use crate::file::{Record, VecFile};
use crate::hex;
use osis_base::{Actor, KeyActorId, KeyId, Tid, Value, encode};
use osis_crypto::*;

const EPH: [u8; 32] = [0x0c; 32];
const M: [u8; 32] = [0x0d; 32];

fn actor_bytes(a: &Actor) -> Vec<u8> {
    match a {
        Actor::Thing(t) => t.as_bytes().to_vec(),
        Actor::Key(k) => k.0.to_vec(),
    }
}

/// `[thing, key, actor, [key*]]`, encoded here independently of osis-crypto.
fn ad(s: &SealSlot) -> Vec<u8> {
    let to = s.to.iter().map(|k| Value::bytes(&k.0)).collect();
    encode(&Value::List(vec![Value::bytes(s.thing.as_bytes()), Value::bytes(&s.key.0), Value::Bytes(actor_bytes(s.actor)), Value::List(to)]))
}

pub fn seals() -> VecFile {
    let seeds = [s32(0x05), s32(0x06)];
    let [one, two] = [0, 1].map(|i| KemSecret::derive(&seeds[i]));
    let mut cases = Vec::new();

    let sealed = seal(one.public(), b"ad", b"payload", &mut FixedRng::new(&[&EPH, &M])).unwrap();
    let hybrid = |name: &str| case(name, "spec/crypto.md §1").with("recipient-kem-seed", hex(seeds[0].expose()));
    cases.push(hybrid("hybrid sealed payload").with("recipient-public", hex(one.public().as_bytes())).with("ephemeral", hex(&EPH)).with("mlkem-m", hex(&M)).with("ad", hex(b"ad")).with("payload", hex(b"payload")).with("sealed", hex(&sealed)));
    let mut t = sealed.clone();
    *t.last_mut().unwrap() ^= 1;
    assert_eq!(open_sealed(&one, b"ad", &t), Err(Error::Decrypt));
    cases.push(hybrid("hybrid sealed payload tampered").with("ad", hex(b"ad")).with("sealed", hex(&t)).with("reject", "decrypt"));
    assert_eq!(open_sealed(&one, b"ae", &sealed), Err(Error::Decrypt));
    cases.push(hybrid("hybrid sealed payload wrong ad").with("ad", hex(b"ae")).with("sealed", hex(&sealed)).with("reject", "decrypt"));

    // a seal to each kind of actor, and a joint one, opened by all its keys together alone
    let (thing, key, secret) = (Tid::from_bytes([1; 24]), KeyId([2; 32]), s32(9));
    let (m, k) = (Actor::Thing(Tid::from_bytes([3; 24])), Actor::Key(KeyActorId([4; 32])));
    let (a, b) = (KeyId([5; 32]), KeyId([6; 32]));
    for (name, actor, to, with) in [("seal to a key actor", k, vec![], vec![&one]), ("seal to a thing actor", m, vec![a], vec![&one]), ("joint seal", m, vec![a, b], vec![&one, &two])] {
        let slot = SealSlot { thing: &thing, key: &key, actor: &actor, to: &to };
        let draws: Vec<&[u8]> = with.iter().flat_map(|_| [&EPH[..], &M[..]]).collect();
        let v = make_seal(&slot, &with.iter().map(|s| s.public()).collect::<Vec<_>>(), &secret, &mut FixedRng::new(&draws)).unwrap();
        assert_eq!(open_seal(&slot, &with, &v).unwrap(), secret);
        let mut r: Record = case(name, "spec/wire.md §7").with("thing", hex(thing.as_bytes())).with("key", hex(&key.0)).with("actor", hex(&actor_bytes(&actor)));
        for (i, s) in seeds.iter().take(with.len()).enumerate() {
            r = r.with(&format!("kem-seed-{i}"), hex(s.expose())).with(&format!("ephemeral-{i}"), hex(&EPH)).with(&format!("mlkem-m-{i}"), hex(&M));
        }
        for (i, x) in to.iter().enumerate() {
            r = r.with(&format!("sealed-to-{i}"), hex(&x.0));
        }
        cases.push(r.with("ad", hex(&ad(&slot))).with("read-key", hex(secret.expose())).with("seal", hex(&encode(&v))));
    }
    cases.push(case("seal to the public", "spec/wire.md §7").with("read-key", hex(secret.expose())).with("seal", hex(&encode(&public_seal(&secret)))));

    // a history entry: one key's secret, then another's roles secret
    let nonce = [0x0b; HISTORY_NONCE_LEN];
    let carried = [([0x21; 32], s32(0x22)), ([0x23; 32], s32(0x24))];
    let (n, h) = seal_history(&thing, &key, &secret, &carried, &mut FixedRng::new(&[&nonce])).unwrap();
    assert_eq!(n, nonce);
    assert_eq!(open_history(&thing, &key, &secret, &nonce, 2, &h).unwrap().len(), 2);
    let entry = |name: &str, at: &KeyId| case(name, "spec/wire.md §7").with("thing", hex(thing.as_bytes())).with("key", hex(&at.0)).with("read-key", hex(secret.expose())).with("nonce", hex(&nonce));
    let pt: Vec<u8> = carried.iter().flat_map(|(rest, s)| [*rest, *s.expose()].concat()).collect();
    cases.push(entry("history entry", &key).with("plaintext", hex(&pt)).with("sealed", hex(&h)));
    assert!(open_history(&thing, &a, &secret, &nonce, 2, &h).is_err());
    cases.push(entry("history entry at another key", &a).with("sealed", hex(&h)).with("reject", "decrypt"));

    VecFile { header: generated_header("seal", "spec/wire.md §7"), cases }
}
