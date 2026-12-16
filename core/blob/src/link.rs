//! Links (spec/wire.md §10, spec/links.md §1 Link): the canonical layout, caps and the text
//! form `osis://link/` + unpadded base64url. A link's peers are dial hints (`DialHint`).

use osis_base::base64url;
use crate::cbor::{get_bytes, get_tid, get_uint, tid};
use crate::Error;
use osis_base::cbor::{Limits, decode, encode};
use osis_base::format::MAX_URL_BYTES;
use osis_base::{Tid, Value};
use osis_crypto::Secret32;

/// A node's dialable key and URLs: a dial hint (spec/wire.md §10 `peer`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DialHint {
    pub dialable: [u8; 32],
    pub urls: Vec<String>,
}

impl DialHint {
    /// `[dialable, [url*]]` (spec/wire.md §10 `peer`).
    pub fn to_value(&self) -> Value {
        Value::List(vec![Value::bytes(&self.dialable), Value::List(self.urls.iter().map(|u| Value::Str(u.clone())).collect())])
    }

    /// From `[dialable, [url*]]`: at most `max_urls` URLs, each at most `MAX_URL_BYTES`.
    pub fn from_value(v: &Value, max_urls: usize, what: &'static str) -> Result<DialHint, Error> {
        let Value::List(d) = v else { return Err(Error::Malformed(what)) };
        let [k, Value::List(urls)] = d.as_slice() else { return Err(Error::Malformed(what)) };
        if urls.len() > max_urls {
            return Err(Error::Malformed(what));
        }
        let urls = urls
            .iter()
            .map(|u| match u {
                Value::Str(u) if u.len() <= MAX_URL_BYTES => Ok(u.clone()),
                _ => Err(Error::Malformed(what)),
            })
            .collect::<Result<_, _>>()?;
        Ok(DialHint { dialable: get_bytes(k, "dialable key")?, urls })
    }
}

const MAX_PEERS: usize = 4;
const MAX_URLS: usize = 4;
const FORMAT: i64 = 1;
/// A locator's format (spec/wire.md §10).
const PUBLIC_FORMAT: i64 = 2;
const LINK_PREFIX: &str = "osis://link/";
/// Far above the largest layout the caps allow.
const LIMITS: Limits = Limits::new(8, 16 * 1024);

/// `Link := [1, seed, target, k, [peer*], ? flags]` (spec/wire.md §10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareLink {
    /// L's seed.
    pub seed: Secret32,
    pub target: Tid,
    pub k: Tid,
    /// The nodes to dial for first contact (spec/wire.md §10 `peer`).
    pub peers: Vec<DialHint>,
    /// `flags` bit 0: the redemption removes L's own grant (spec/links.md §1 Single use).
    pub single_use: bool,
}

/// A link's peers as a sharer node makes them (spec/wire.md §10): itself, `own` with one
/// `peer://` URL of its `relays` (relay items, in order, those that would take the URL past
/// 256 bytes left out), then each of its configured addresses `dial` of another key, in order,
/// while there is room.
pub fn link_peers(own: [u8; 32], relays: &[String], dial: &[crate::Address]) -> Vec<DialHint> {
    let mut items: Vec<String> = Vec::new();
    for r in relays {
        items.push(r.clone());
        if osis_base::peer_url(&items).len() > MAX_URL_BYTES {
            items.pop();
        }
    }
    let mut out = vec![DialHint { dialable: own, urls: vec![osis_base::peer_url(&items)] }];
    for a in dial {
        if out.len() == MAX_PEERS {
            break;
        }
        if a.url.len() <= MAX_URL_BYTES && !out.iter().any(|p| p.dialable == a.key) {
            out.push(DialHint { dialable: a.key, urls: vec![a.url.clone()] });
        }
    }
    out
}

/// `flags` bit 0 of a link.
const FLAG_SINGLE_USE: i64 = 1;

fn check_url(u: &str) -> Result<(), Error> {
    if u.len() > MAX_URL_BYTES {
        return Err(Error::Malformed("url longer than 256 bytes"));
    }
    Ok(())
}

/// A link's format: 1 a share link, 2 a locator (spec/wire.md §10).
fn format_of(v: &Value) -> Result<u64, Error> {
    match get_uint(v, "format")? {
        n @ (1 | 2) => Ok(n),
        n => Err(Error::UnknownVersion(n)),
    }
}

/// `[peer*]`, checked against the caps (spec/wire.md §10).
pub fn peers_value(peers: &[DialHint]) -> Result<Value, Error> {
    if peers.len() > MAX_PEERS {
        return Err(Error::Malformed("more than 4 peers"));
    }
    let mut out = Vec::with_capacity(peers.len());
    for p in peers {
        if p.urls.len() > MAX_URLS {
            return Err(Error::Malformed("more than 4 URLs"));
        }
        p.urls.iter().try_for_each(|r| check_url(r))?;
        out.push(p.to_value());
    }
    Ok(Value::List(out))
}

/// Peers from `[peer*]`, checked against the caps (spec/wire.md §10).
pub fn peers_from(peers: &[Value]) -> Result<Vec<DialHint>, Error> {
    if peers.len() > MAX_PEERS {
        return Err(Error::Malformed("more than 4 peers"));
    }
    peers.iter().map(|p| DialHint::from_value(p, MAX_URLS, "link peer")).collect()
}

fn text_of(v: &Value) -> String {
    format!("{LINK_PREFIX}{}", base64url::encode(&encode(v)))
}

fn value_of_text(s: &str) -> Result<Value, Error> {
    let rest = s.strip_prefix(LINK_PREFIX).ok_or(Error::Malformed("text form prefix"))?;
    Ok(decode(&base64url::decode(rest).ok_or(Error::Malformed("base64url"))?, &LIMITS)?)
}

/// A link of either format (spec/wire.md §10), as a redeemer reads its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Share(ShareLink),
    Locator(Locator),
}

impl Link {
    /// The thing it names.
    pub fn target(&self) -> Tid {
        match self {
            Link::Share(l) => l.target,
            Link::Locator(l) => l.target,
        }
    }

    pub fn to_text(&self) -> Result<String, Error> {
        match self {
            Link::Share(l) => l.to_text(),
            Link::Locator(l) => l.to_text(),
        }
    }

    pub fn from_value(v: &Value) -> Result<Link, Error> {
        let Value::List(items) = v else { return Err(Error::Malformed("link")) };
        match format_of(items.first().ok_or(Error::Malformed("link"))?)? {
            1 => Ok(Link::Share(ShareLink::from_value(v)?)),
            _ => Ok(Link::Locator(Locator::from_value(v)?)),
        }
    }

    pub fn from_text(s: &str) -> Result<Link, Error> {
        Link::from_value(&value_of_text(s)?)
    }
}

/// `Link := [2, target, [peer*], ? point]` (spec/wire.md §10): a thing the public reads and
/// the nodes to dial; no secret; `point` the sharing point whose open covers the target, where
/// the target is none (spec/links.md §5 Redeeming a locator).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locator {
    pub target: Tid,
    pub peers: Vec<DialHint>,
    /// The sharing point covering the target, where it is not the target.
    pub point: Option<Tid>,
}

impl Locator {
    /// The sharing point the redeemer opens.
    pub fn followed(&self) -> Tid {
        self.point.unwrap_or(self.target)
    }

    pub fn to_value(&self) -> Result<Value, Error> {
        let mut v = vec![Value::Int(PUBLIC_FORMAT), tid(&self.target), peers_value(&self.peers)?];
        v.extend(self.point.as_ref().map(tid));
        Ok(Value::List(v))
    }

    pub fn from_value(v: &Value) -> Result<Locator, Error> {
        let Value::List(items) = v else { return Err(Error::Malformed("link")) };
        let (f, target, peers, point) = match items.as_slice() {
            [f, t, Value::List(p)] => (f, t, p, None),
            [f, t, Value::List(p), i] => (f, t, p, Some(i)),
            _ => return Err(Error::Malformed("link")),
        };
        if format_of(f)? != 2 {
            return Err(Error::Malformed("not a locator"));
        }
        let target = get_tid(target, "link target")?;
        let point = point.map(|i| get_tid(i, "link sharing point")).transpose()?;
        if point == Some(target) {
            return Err(Error::Malformed("link sharing point is its target"));
        }
        Ok(Locator { target, peers: peers_from(peers)?, point })
    }

    pub fn to_text(&self) -> Result<String, Error> {
        Ok(text_of(&self.to_value()?))
    }
}

impl ShareLink {
    /// The unit the redeemer follows: K's tid (spec/sync-store.md §2).
    pub fn unit_tid(&self) -> Tid {
        self.k
    }

    /// The value the text form encodes (spec/wire.md §10); the conformance vectors and the link
    /// fuzz target build and judge it directly.
    pub fn to_value(&self) -> Result<Value, Error> {
        let mut v = vec![
            Value::Int(FORMAT),
            Value::bytes(self.seed.expose()),
            tid(&self.target),
            tid(&self.k),
            peers_value(&self.peers)?,
        ];
        // `flags` only when a bit is set: one encoding per link
        if self.single_use {
            v.push(Value::Int(FLAG_SINGLE_USE));
        }
        Ok(Value::List(v))
    }

    pub fn from_value(v: &Value) -> Result<ShareLink, Error> {
        let Value::List(items) = v else { return Err(Error::Malformed("link")) };
        let (f, rest) = items.split_first().ok_or(Error::Malformed("link"))?;
        if format_of(f)? != 1 {
            return Err(Error::Malformed("not a share link"));
        }
        let (rest, single_use) = match rest {
            [head @ .., flags] if rest.len() == 5 => {
                let f = get_uint(flags, "link flags")?;
                if f == 0 || f & !(FLAG_SINGLE_USE as u64) != 0 {
                    return Err(Error::Malformed("link flags"));
                }
                (head, true)
            }
            _ => (rest, false),
        };
        let [seed, target, k, Value::List(peers)] = rest else { return Err(Error::Malformed("link")) };
        Ok(ShareLink {
            seed: Secret32::from_bytes(get_bytes(seed, "link seed")?),
            target: get_tid(target, "link target")?,
            k: get_tid(k, "link k")?,
            peers: peers_from(peers)?,
            single_use,
        })
    }

    pub fn to_text(&self) -> Result<String, Error> {
        Ok(text_of(&self.to_value()?))
    }

    /// A share link's text (a locator's is no share link: `Link::from_text` reads either).
    pub fn from_text(s: &str) -> Result<ShareLink, Error> {
        ShareLink::from_value(&value_of_text(s)?)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn link() -> ShareLink {
        ShareLink {
            seed: Secret32::from_bytes([1; 32]),
            target: Tid::from_bytes([2; 15]),
            k: Tid::from_bytes([3; 15]),
            peers: vec![DialHint { dialable: [6; 32], urls: vec!["quic://example.org:4040".into()] }],
            single_use: false,
        }
    }

    // spec/wire.md §10 (reserved flags): `flags` is present only with a bit set; a zero or
    // unknown flag is refused.
    #[test]
    fn flags() {
        let mut l = link();
        assert!(matches!(l.to_value().unwrap(), Value::List(v) if v.len() == 5));
        l.single_use = true;
        let v = l.to_value().unwrap();
        assert!(matches!(&v, Value::List(x) if x.len() == 6 && x[5] == Value::Int(1)));
        assert_eq!(ShareLink::from_value(&v).unwrap(), l);
        for bad in [0, 2, 3] {
            let mut v = v.clone();
            if let Value::List(x) = &mut v {
                x[5] = Value::Int(bad);
            }
            assert!(ShareLink::from_value(&v).is_err(), "flags {bad}");
        }
    }

    // spec/wire.md §10: the link layout and text form round trip, with and without peers;
    // the seed is not printed by Debug.
    #[test]
    fn round_trips() {
        let l = link();
        let t = l.to_text().unwrap();
        assert!(t.starts_with("osis://link/"));
        assert_eq!(ShareLink::from_text(&t).unwrap(), l);
        let mut bare = link();
        bare.peers.clear();
        assert_eq!(ShareLink::from_text(&bare.to_text().unwrap()).unwrap(), bare);
        assert!(!format!("{l:?}").contains("[1, 1"));
    }

    // spec/wire.md §10 (the nodes to dial for first contact): the sharer first, its relays as one `peer://` URL, those
    // that would take it past 256 bytes left out; then its configured addresses of other keys, in
    // order, up to 4 peers.
    #[test]
    fn peers_are_the_sharer_then_its_configured_addresses() {
        let relay = |b: u8| format!("{}@[2001:db8::{b}]:4040", "ab".repeat(32));
        let at = |k: u8| crate::Address { url: format!("quic://n{k}.example:4040"), key: [k; 32] };
        let p = link_peers([1; 32], &[relay(1), relay(2), relay(3)], &[at(1), at(2), at(2), at(3), at(4), at(5)]);
        assert_eq!(p[0].urls, vec![format!("peer://{} {}", relay(1), relay(2))], "a third relay would pass 256 bytes");
        assert_eq!(p.iter().map(|x| x.dialable[0]).collect::<Vec<_>>(), [1, 2, 3, 4], "own key once, then in order, distinct");
        assert_eq!(p[1].urls, vec![at(2).url]);
        assert_eq!(link_peers([1; 32], &[], &[])[0].urls, vec!["peer://".to_string()], "no relay: LAN only");
    }

    // spec/wire.md §10: caps (4 peers, 4 URLs per peer, 256-byte URLs); an unknown format
    // parks.
    #[test]
    fn caps() {
        let mut l = link();
        l.peers = vec![l.peers[0].clone(); 5];
        assert!(l.to_value().is_err());
        let mut l = link();
        l.peers[0].urls = vec!["r".into(); 5];
        assert!(l.to_value().is_err());
        let mut l = link();
        l.peers[0].urls = vec!["r".repeat(257)];
        assert!(l.to_value().is_err());
        let mut v = link().to_value().unwrap();
        if let Value::List(items) = &mut v {
            items[0] = Value::Int(3);
        }
        assert_eq!(Link::from_value(&v), Err(Error::UnknownVersion(3)));
        assert!(ShareLink::from_text("osis://link/!!").is_err());
        // as read: peers, and a peer's URLs
        let hint = |n: usize| Value::List(vec![Value::bytes(&[1; 32]), Value::List(vec![Value::Str("r".into()); n])]);
        assert_eq!(peers_from(&vec![hint(0); 4]).map(|p| p.len()), Ok(4));
        assert_eq!(peers_from(&vec![hint(0); 5]), Err(Error::Malformed("more than 4 peers")));
        assert!(DialHint::from_value(&hint(4), 4, "peer").is_ok());
        assert_eq!(DialHint::from_value(&hint(5), 4, "peer"), Err(Error::Malformed("peer")));
    }

    // spec/wire.md §10: a URL of exactly 256 bytes is within every cap (written, read, kept as
    // a dial hint, a relay that brings `peer://` to it kept); one byte more is refused by each.
    #[test]
    fn url_cap_is_inclusive() {
        let (max, over) = ("u".repeat(MAX_URL_BYTES), "u".repeat(MAX_URL_BYTES + 1));
        let mut l = link();
        l.peers[0].urls = vec![max.clone()];
        let v = l.to_value().unwrap();
        assert_eq!(ShareLink::from_value(&v).unwrap(), l, "written and read");
        l.peers[0].urls = vec![over.clone()];
        assert!(l.to_value().is_err(), "written");
        let hint = |u: &str| DialHint { dialable: [6; 32], urls: vec![u.into()] }.to_value();
        assert!(DialHint::from_value(&hint(&over), MAX_URLS, "t").is_err(), "read");
        let at = |u: &str| crate::Address { url: u.into(), key: [2; 32] };
        assert_eq!(link_peers([1; 32], &[], &[at(&max)]).len(), 2, "a dial hint");
        assert_eq!(link_peers([1; 32], &[], &[at(&over)]).len(), 1, "a dial hint");
        let room = MAX_URL_BYTES - osis_base::peer_url(&[]).len();
        assert_eq!(link_peers([1; 32], &["r".repeat(room)], &[])[0].urls[0].len(), MAX_URL_BYTES, "a relay");
        assert_eq!(link_peers([1; 32], &["r".repeat(room + 1)], &[])[0].urls[0], osis_base::peer_url(&[]), "a relay");
    }

    // spec/wire.md §10 (locator): format 2, target and peers, no seed, and the sharing point
    // covering the target; read as a locator only, its text round trips.
    #[test]
    fn locators() {
        let l = link();
        let k = l.k;
        let p = Locator { target: l.target, peers: l.peers.clone(), point: None };
        let t = p.to_text().unwrap();
        assert_eq!(Link::from_text(&t).unwrap(), Link::Locator(p.clone()));
        assert_eq!(Link::from_text(&l.to_text().unwrap()).unwrap(), Link::Share(l));
        // each reads its own format alone, whatever the rest
        let share = link().to_value().unwrap();
        for (v, n, share_reads) in [(p.to_value().unwrap(), 1, false), (share, 2, true)] {
            let Value::List(mut x) = v else { panic!() };
            x[0] = Value::Int(n);
            let v = Value::List(x);
            let got = if share_reads { ShareLink::from_value(&v).map(drop) } else { Locator::from_value(&v).map(drop) };
            assert_eq!(got, Err(Error::Malformed(if share_reads { "not a share link" } else { "not a locator" })));
        }
        let Value::List(mut items) = p.to_value().unwrap() else { panic!() };
        items.push(Value::Int(1));
        assert!(Link::from_value(&Value::List(items.clone())).is_err(), "no flags");
        let d = Locator { point: Some(k), ..p.clone() };
        assert_eq!(Link::from_text(&d.to_text().unwrap()).unwrap(), Link::Locator(d.clone()), "a target under a sharing point names it");
        let same = Locator { point: Some(p.target), ..p };
        assert!(Link::from_text(&same.to_text().unwrap()).is_err(), "a sharing point names none");
        let Value::List(mut items) = d.to_value().unwrap() else { panic!() };
        items.push(Value::Int(1));
        assert!(Link::from_value(&Value::List(items)).is_err(), "nothing past the sharing point");
    }
}
