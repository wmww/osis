//! `seal/`: hybrid sealed payloads, the seals of a read key in each form, history entries, hidden values and what
//! is padded (spec/crypto.md §1, §4, spec/keys.md §3, §7, spec/wire.md §7). Generated. Randomness a seal draws is listed in draw
//! order: per layer `ephemeral` (X25519 private key), then `mlkem-m`.

use super::{FixedRng, case, generated_header, s32};
use crate::file::{Record, VecFile};
use crate::hex;
use osis_base::{ActorId, ActorKeyId, KeyId, Tid, Value, encode};
use osis_crypto::*;

const EPH: [u8; 32] = [0x0c; 32];
const M: [u8; 32] = [0x0d; 32];

/// `[of, key, actor, [key+]]`, encoded here independently of osis-crypto.
fn ad(s: &SealSlot) -> Vec<u8> {
    let to = s.to.iter().map(|k| Value::bytes(&k.0)).collect();
    encode(&Value::List(vec![Value::bytes(s.of), Value::bytes(s.key), Value::bytes(s.actor.as_bytes()), Value::List(to)]))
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

    // a seal to an actor's one key, and a joint one, opened by all its keys together alone
    let (thing, key, secret) = (Tid::from_bytes([1; 24]), KeyId([2; 32]), s32(9));
    let actor = ActorId::from_bytes([3; 32]);
    let (a, b) = (ActorKeyId([5; 32]), ActorKeyId([6; 32]));
    for (name, to, with) in [("seal to an actor", vec![a], vec![&one]), ("joint seal", vec![a, b], vec![&one, &two])] {
        let slot = SealSlot { of: thing.as_bytes(), key: &key.0, actor: &actor, to: &to };
        let draws: Vec<&[u8]> = with.iter().flat_map(|_| [&EPH[..], &M[..]]).collect();
        let v = make_seal(&slot, &with.iter().map(|s| s.public()).collect::<Vec<_>>(), &secret, &mut FixedRng::new(&draws)).unwrap();
        assert_eq!(open_seal(&slot, &with, &v).unwrap(), secret);
        let mut r: Record = case(name, "spec/wire.md §7").with("of", hex(thing.as_bytes())).with("key", hex(&key.0)).with("actor", hex(actor.as_bytes()));
        for (i, s) in seeds.iter().take(with.len()).enumerate() {
            r = r.with(&format!("kem-seed-{i}"), hex(s.expose())).with(&format!("ephemeral-{i}"), hex(&EPH)).with(&format!("mlkem-m-{i}"), hex(&M));
        }
        for (i, x) in to.iter().enumerate() {
            r = r.with(&format!("sealed-to-{i}"), hex(&x.0));
        }
        cases.push(r.with("ad", hex(&ad(&slot))).with("secret", hex(secret.expose())).with("seal", hex(&encode(&v))));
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
    assert!(open_history(&thing, &KeyId(a.0), &secret, &nonce, 2, &h).is_err());
    cases.push(entry("history entry at another key", &KeyId(a.0)).with("sealed", hex(&h)).with("reject", "decrypt"));

    // what is under a read key beside content: a hidden value, and the two that are padded and name no key
    let own = |name: &str, spec: &str, sealed: Vec<u8>| case(name, spec).with("read-key", hex(secret.expose())).with("nonce", hex(&nonce)).with("plaintext", hex(b"value")).with("sealed", hex(&sealed));
    let hidden = seal_hidden(&thing, "seeds.0", &key, &secret, b"value", &mut FixedRng::new(&[&nonce])).unwrap();
    cases.push(own("hidden value", "spec/crypto.md §4 Hidden value", hidden).with("thing", hex(thing.as_bytes())).with("ak", "seeds.0").with("key", hex(&key.0)));
    let digest = [0x25; 32];
    let inner_author = seal_inner_author(&digest, &secret, b"value", &mut FixedRng::new(&[&nonce])).unwrap();
    assert_eq!(inner_author.len(), nonce.len() + 8 + 16, "five bytes and the marker, to a power of two");
    cases.push(own("inner author", "spec/crypto.md §4 Inner author", inner_author).with("inner-digest", hex(&digest)));
    let told = seal_told(&actor, &secret, b"value", &mut FixedRng::new(&[&nonce])).unwrap();
    assert_eq!(told.len(), nonce.len() + 65_536 + 16);
    cases.push(own("told", "spec/crypto.md §4 Told", told).with("actor", hex(actor.as_bytes())));

    VecFile { header: generated_header("seal", "spec/wire.md §7"), cases }
}
