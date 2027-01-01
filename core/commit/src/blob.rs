//! Commit blob plaintext `[Header, [sig+], Opt(inner_author), [Section*]]` and its
//! opened form, the commit's held parts (spec/wire.md §4).
//!
//! Confidentiality invariants (spec/wire.md §4, spec/sync-judgement.md §1):
//! - a section holds the parts of one reader, sealed under a section key that encrypts this one
//!   plaintext (nonce zero, used once) and nothing else ever: the key is `kdf("section", data key
//!   or blob key, commit ID || nonce)` with a random nonce carried in the section
//!   (`osis_crypto::section_key`), so a rewrite seals the section again under a new key;
//! - the AEAD takes the commit ID as AD and the key derives from it, so a section opens only
//!   inside its own commit;
//! - a reader that cannot open a section learns its `ai` list, the key it is under and its
//!   size, nothing else, and copies it verbatim into a fresh encryption (`seal_commit`'s
//!   `extra`).

use crate::cbor::{item, strictly_ascending};
use crate::header::{Header, LIMITS};
use crate::Error;
use osis_base::cbor::{Item, MAJOR_ARRAY, MAJOR_UINT, head, put_array, put_bytes, put_uint};
use osis_base::{CommitId, KeyId};
use osis_crypto::{CryptoRng, Domain, SECTION_NONCE_LEN, Secret32, Signatures, ActingSecrets};
use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::sync::Arc;

/// One delta of a commit blob: its aspect's index and canonical delta (or snapshot) bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub ai: usize,
    pub delta: Vec<u8>,
}

/// A commit as a node holds it: the header, its signatures and the parts it opened (its stored form,
/// `[Header, [sig+], Opt(inner_author), [Part*]]`; without parts, the commit blob plaintext without sections).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitBlob {
    pub header: Header,
    pub sigs: Sigs,
    /// Sorted by `ai`, distinct.
    pub parts: Vec<Part>,
}

/// What goes with a header in every copy of a commit and is no part of its ID (spec/wire.md §4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sigs {
    /// Over the commit ID, by each key the header names.
    pub signatures: Signatures,
    /// Who made it, sealed: the bytes whose hash the header holds (`Header::inner_author`).
    pub inner_author: Option<Arc<[u8]>>,
}

impl Sigs {
    /// The signatures of commit `id` by `by`, beside `inner_author`.
    pub fn signed(id: &CommitId, by: &ActingSecrets, inner_author: Option<Arc<[u8]>>, rng: &mut dyn CryptoRng) -> Result<Sigs, Error> {
        Ok(Sigs { signatures: by.sign(Domain::Commit, &id.0, rng)?, inner_author })
    }

    /// Bytes they take in a blob.
    pub fn encoded_len(&self) -> usize {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        out.len()
    }

    fn encode_into(&self, out: &mut Vec<u8>) {
        put_array(out, self.signatures.iter().len());
        self.signatures.iter().for_each(|s| put_bytes(out, s.as_bytes()));
        put_array(out, usize::from(self.inner_author.is_some()));
        self.inner_author.iter().for_each(|m| put_bytes(out, m));
    }

    fn read(sigs: Item, inner_author: Item) -> Result<Sigs, Error> {
        let bytes = |v: Item, what| v.as_bytes().map(<[u8]>::to_vec).ok_or(Error::Malformed(what));
        let raw = item::list(sigs)?.iter().map(|s| bytes(s, "commit signature")).collect::<Result<Vec<_>, _>>()?;
        let inner_author = item::opt(inner_author)?.map(|m| bytes(m, "who made a commit")).transpose()?;
        Ok(Sigs { signatures: Signatures::from_raw(raw.iter().map(Vec::as_slice))?, inner_author: inner_author.map(Arc::from) })
    }

    /// Whether they are what goes with `h`: one signature per key it names, and the inner author it holds the hash of. So no
    /// copy says less of who made the commit than another.
    fn check(&self, h: &Header) -> Result<(), Error> {
        if self.signatures.iter().len() != h.by.keys().len() {
            return Err(Error::Malformed("signatures other than one per key"));
        }
        if self.inner_author.as_ref().map(|m| osis_base::hash::hash(m)) != h.inner_author {
            return Err(Error::Malformed("another inner author than the header's"));
        }
        Ok(())
    }
}

impl CommitBlob {
    pub fn id(&self) -> CommitId {
        self.header.id()
    }

    /// The part on aspect `ai`, if held (a search: `parts` is sorted).
    pub fn part(&self, ai: usize) -> Option<&Part> {
        self.parts.binary_search_by_key(&ai, |p| p.ai).ok().and_then(|i| self.parts.get(i))
    }

    /// Canonical bytes of the opened form (unpadded).
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        head(&mut out, MAJOR_ARRAY, 4);
        self.header.encode_into(&mut out);
        self.sigs.encode_into(&mut out);
        encode_parts(&self.parts, &mut out);
        out
    }

    /// Decodes the opened form. Linked header lists stay unresolved; part indices are checked
    /// against the header by [`crate::verify_part`].
    pub fn decode(b: &[u8]) -> Result<CommitBlob, Error> {
        let Some([hv, sv, mv, pv]) = item::list(Item::parse(b, &LIMITS)?)?.tuple() else { return Err(Error::Malformed("commit blob arity")) };
        let blob = CommitBlob { header: Header::read(hv, false)?, sigs: Sigs::read(sv, mv)?, parts: decode_parts(pv)? };
        if blob.encode() != b {
            return Err(Error::Malformed("commit blob not canonical"));
        }
        blob.sigs.check(&blob.header)?;
        Ok(blob)
    }

    /// `decode` of a commit this node stored, checked when it arrived and written canonical by
    /// `encode`: decode-only (no canonical re-encode) and each part's delta kept as its stored
    /// bytes, never decoded here. Only for bytes this node wrote from a blob `decode` accepted
    /// (stored and pending rows; a parked row of raw bytes fails here on its version, and what
    /// applies it decodes it with `decode`); never for bytes from a peer.
    pub fn decode_stored(b: &[u8]) -> Result<CommitBlob, Error> {
        let mut r = osis_base::cbor::Reader::new(b);
        if r.array()? != 4 {
            return Err(Error::Malformed("commit blob arity"));
        }
        let mut next = || -> Result<Item, Error> { Ok(Item::parse(r.item()?, &LIMITS)?) };
        let header = Header::read(next()?, true)?;
        let sigs = Sigs::read(next()?, next()?)?;
        let mut parts = Vec::new();
        for _ in 0..r.array()? {
            if r.array()? != 2 {
                return Err(Error::Malformed("part arity"));
            }
            let ai = usize::try_from(r.uint()?).map_err(|_| Error::Malformed("index too large"))?;
            if r.peek_major() != Some(MAJOR_ARRAY) {
                return Err(Error::Malformed("part delta"));
            }
            parts.push(Part { ai, delta: r.item()?.to_vec() });
        }
        r.end()?;
        if !strictly_ascending(&parts, |p| p.ai) {
            return Err(Error::Malformed("parts not sorted and distinct"));
        }
        Ok(CommitBlob { header, sigs, parts })
    }

    /// Aspects whose delta this blob does not hold (purged, or in a section not opened).
    pub fn missing(&self) -> Vec<usize> {
        (0..self.header.aspects.len()).filter(|ai| self.part(*ai).is_none()).collect()
    }
}

/// `[Part*]` (a part `[ai, delta]`) by concatenation: delta bytes are already canonical items.
fn encode_parts(parts: &[impl Borrow<Part>], out: &mut Vec<u8>) {
    head(out, MAJOR_ARRAY, parts.len() as u64);
    for p in parts {
        let p = p.borrow();
        head(out, MAJOR_ARRAY, 2);
        head(out, MAJOR_UINT, p.ai as u64);
        out.extend_from_slice(&p.delta);
    }
}

/// Encoded length of one part.
pub(crate) fn part_len(p: &Part) -> usize {
    use osis_base::cbor::head_len;
    (head_len(2) + head_len(p.ai as u64)).saturating_add(p.delta.len())
}

/// The parts of a `[Part*]` value: sorted by `ai`, distinct.
fn decode_parts(pv: Item) -> Result<Vec<Part>, Error> {
    let mut parts = Vec::new();
    for p in item::list(pv)? {
        let Some([ai, d]) = item::list(p)?.tuple() else { return Err(Error::Malformed("part arity")) };
        if d.as_list().is_none() {
            return Err(Error::Malformed("part delta"));
        }
        parts.push(Part { ai: item::idx(ai)?, delta: d.bytes().to_vec() });
    }
    if !strictly_ascending(&parts, |p| p.ai) {
        return Err(Error::Malformed("parts not sorted and distinct"));
    }
    Ok(parts)
}

/// One section of a commit blob `[[ai*], Opt(key_id), nonce, ciphertext]` (spec/wire.md §4): the
/// part indices of its parts (ascending, distinct, each with a part inside), the thing's data key
/// it is sealed `under` (`None`: the blob key, as a copy's and a role commit's), the nonce its key
/// derives from with that key (`osis_crypto::section_key`), the parts sealed under that key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub ais: Vec<usize>,
    pub under: Option<KeyId>,
    pub nonce: [u8; SECTION_NONCE_LEN],
    pub ciphertext: Vec<u8>,
}

impl Section {
    /// Hash of the section's encoding: what a node that cannot open it compares of it
    /// (spec/sync-compaction.md §1 Duplicates).
    pub fn digest(&self) -> [u8; 32] {
        let mut out = Vec::with_capacity(self.encoded_len());
        self.put(&mut out);
        osis_base::hash::hash(&out)
    }

    /// Its canonical encoding (a seal's kept section, `SectionSeal::Verbatim`).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.encoded_len());
        self.put(&mut out);
        out
    }

    /// `to_bytes` read back: only for bytes this node wrote.
    pub fn from_bytes(b: &[u8]) -> Result<Section, Error> {
        let s = Section::read(Item::parse(b, &LIMITS)?)?;
        if s.to_bytes() != b {
            return Err(Error::Malformed("section not canonical"));
        }
        Ok(s)
    }

    /// Encoded length.
    pub fn encoded_len(&self) -> usize {
        use osis_base::cbor::head_len;
        let ais = head_len(self.ais.len() as u64) + self.ais.iter().map(|a| head_len(*a as u64)).sum::<usize>();
        let under = 1 + self.under.map_or(0, |k| head_len(k.0.len() as u64) + k.0.len());
        head_len(4) + ais + under + head_len(SECTION_NONCE_LEN as u64) + SECTION_NONCE_LEN + head_len(self.ciphertext.len() as u64) + self.ciphertext.len()
    }

    fn put(&self, out: &mut Vec<u8>) {
        put_array(out, 4);
        put_array(out, self.ais.len());
        self.ais.iter().for_each(|a| put_uint(out, *a as u64));
        put_array(out, usize::from(self.under.is_some()));
        self.under.iter().for_each(|k| put_bytes(out, &k.0));
        put_bytes(out, &self.nonce);
        put_bytes(out, &self.ciphertext);
    }

    fn read(v: Item) -> Result<Section, Error> {
        let Some([ais, under, nonce, ct]) = item::list(v)?.tuple() else { return Err(Error::Malformed("section arity")) };
        let ais = item::list(ais)?.iter().map(item::idx).collect::<Result<Vec<_>, _>>()?;
        if !strictly_ascending(&ais, |a| *a) {
            return Err(Error::Malformed("section aspects not ascending and distinct"));
        }
        let under = item::opt(under)?.map(item::bytes).transpose()?.map(KeyId);
        let nonce = nonce.as_bytes().and_then(|n| <[u8; SECTION_NONCE_LEN]>::try_from(n).ok()).ok_or(Error::Malformed("section nonce"))?;
        let ciphertext = ct.as_bytes().ok_or(Error::Malformed("section ciphertext"))?.to_vec();
        Ok(Section { ais, under, nonce, ciphertext })
    }

    /// Opens this section with `secret`, the key it is under: its parts, exactly on the aspects listed, with the section key
    /// (what a seal keeps, `SectionSeal`). `None`: that key does not open it. A section that opens to parts disagreeing
    /// with its list is bad input.
    ///
    /// Every reader tries the one key named, whose ID binds it, so what one takes of a section is
    /// what every other takes (XChaCha20-Poly1305 itself commits to no key).
    pub fn open(&self, commit: &CommitId, secret: &Secret32) -> Result<Option<(Vec<Part>, Secret32)>, Error> {
        let key = osis_crypto::section_key(secret, commit, &self.nonce);
        let Ok(pt) = osis_crypto::open_section(commit, &key, &self.ciphertext) else { return Ok(None) };
        // canonical items, each read exactly: what opens is the one encoding of its parts
        let parts = decode_parts(Item::parse(&pt, &LIMITS)?)?;
        if !parts.iter().map(|p| p.ai).eq(self.ais.iter().copied()) {
            return Err(Error::Malformed("section parts disagree with its aspect list"));
        }
        Ok(Some((parts, key)))
    }

    /// Seals `parts` (sorted) under `secret`: data key `under`, else the blob key.
    pub fn seal(commit: &CommitId, parts: &[impl Borrow<Part>], under: Option<KeyId>, secret: &Secret32, rng: &mut dyn CryptoRng) -> Result<Section, Error> {
        Ok(Section::seal_keyed(commit, parts, under, secret, rng)?.0)
    }

    /// `seal`, with the section key (what a seal keeps, `SectionSeal`).
    pub fn seal_keyed(commit: &CommitId, parts: &[impl Borrow<Part>], under: Option<KeyId>, secret: &Secret32, rng: &mut dyn CryptoRng) -> Result<(Section, Secret32), Error> {
        let mut pt = Vec::new();
        encode_parts(parts, &mut pt);
        let (nonce, key, ciphertext) = osis_crypto::seal_section(secret, commit, &pt, rng)?;
        let ais: Vec<usize> = parts.iter().map(|p| p.borrow().ai).collect();
        Ok((Section { ais, under, nonce, ciphertext }, key))
    }
}

/// A commit blob's plaintext as the wire carries it: header, signatures, who made it, sections sorted by
/// their first part index, no aspect in two sections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    pub header: Header,
    pub sigs: Sigs,
    pub sections: Vec<Section>,
}

impl Envelope {
    pub fn id(&self) -> CommitId {
        self.header.id()
    }

    /// Canonical plaintext bytes (unpadded).
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        head(&mut out, MAJOR_ARRAY, 4);
        self.header.encode_into(&mut out);
        self.sigs.encode_into(&mut out);
        put_array(&mut out, self.sections.len());
        self.sections.iter().for_each(|s| s.put(&mut out));
        out
    }

    /// Decodes a commit blob plaintext. Linked header lists stay unresolved; part indices
    /// are checked against the header once resolved.
    pub fn decode(b: &[u8]) -> Result<Envelope, Error> {
        let Some([hv, sv, mv, ss]) = item::list(Item::parse(b, &LIMITS)?)?.tuple() else { return Err(Error::Malformed("commit blob arity")) };
        let header = Header::read(hv, false)?;
        let sigs = Sigs::read(sv, mv)?;
        sigs.check(&header)?;
        let sections = item::list(ss)?.iter().map(Section::read).collect::<Result<Vec<_>, _>>()?;
        if !strictly_ascending(&sections, |s| s.ais.first().copied()) {
            return Err(Error::Malformed("sections not sorted by first aspect"));
        }
        let mut seen = std::collections::BTreeSet::new();
        if sections.iter().flat_map(|s| s.ais.iter()).any(|a| !seen.insert(*a)) {
            return Err(Error::Malformed("an aspect in two sections"));
        }
        if sections.iter().any(|s| s.ais.is_empty()) {
            return Err(Error::Malformed("section aspects not ascending and distinct"));
        }
        // a copy's one section and a role commit's go under the blob key, every other under a key
        // of its thing (spec/wire.md §4 `Section`)
        let keyed = |s: &Section| s.under.is_some();
        if if header.kind.is_role() { sections.iter().any(keyed) } else { sections.len() > 1 && !sections.iter().all(keyed) } {
            return Err(Error::Malformed("a section under no key its commit gives it"));
        }
        let e = Envelope { header, sigs, sections };
        if e.encode() != b {
            return Err(Error::Malformed("commit blob not canonical"));
        }
        Ok(e)
    }

    /// Every part index any section lists, ascending.
    pub fn ais(&self) -> Vec<usize> {
        self.sections.iter().flat_map(|s| s.ais.iter().copied()).collect()
    }

    /// Opens every section `secret_of` gives the secret of (the data key it is under, or the blob
    /// key): the commit with the parts opened, and the sections left sealed.
    pub fn open(&self, mut secret_of: impl FnMut(&Section) -> Option<Secret32>) -> Result<Opened, Error> {
        let id = self.id();
        let mut parts = Vec::new();
        let mut sealed = Vec::new();
        let mut seals = Vec::with_capacity(self.sections.len());
        for s in &self.sections {
            let Some((opened, key)) = secret_of(s).map(|k| s.open(&id, &k)).transpose()?.flatten() else {
                sealed.push(s.clone());
                seals.push(SectionSeal::Verbatim(s.clone()));
                continue;
            };
            seals.push(SectionSeal::Keyed { ais: s.ais.clone(), under: s.under, nonce: s.nonce, key });
            parts.extend(opened);
        }
        parts.sort_by_key(|p| p.ai);
        Ok(Opened { commit: CommitBlob { header: self.header.clone(), sigs: self.sigs.clone(), parts }, sealed, seals })
    }
}

/// What opening an envelope gives: the commit with its opened parts, and the sections no held
/// secret opened (copied verbatim into a fresh encryption).
#[derive(Clone, Debug)]
pub struct Opened {
    pub commit: CommitBlob,
    pub sealed: Vec<Section>,
    /// Every section, in order, as a seal keeps it: keyed where its parts were taken, else as
    /// it came (`regenerate`).
    pub seals: Vec<SectionSeal>,
}

/// One section of a commit blob as the node holding the blob keeps it, to make the blob again
/// byte for byte from the commit as held (`regenerate`; notes/engine-store.md, Blob seals).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SectionSeal {
    /// A section whose parts the commit as held carries: its list, what it is under, nonce and section key;
    /// its contents are the held commit's parts on `ais`.
    Keyed { ais: Vec<usize>, under: Option<KeyId>, nonce: [u8; SECTION_NONCE_LEN], key: Secret32 },
    /// A section kept as it came (not opened here).
    Verbatim(Section),
}

impl SectionSeal {
    /// The part indices its section lists.
    pub fn ais(&self) -> &[usize] {
        match self {
            SectionSeal::Keyed { ais, .. } => ais,
            SectionSeal::Verbatim(s) => &s.ais,
        }
    }
}

/// The envelope of `c` that `seals` were taken of, made again:
/// each keyed section's contents read from `c`'s parts and sealed again under its key, each
/// verbatim one as it came. Fails where `c` lacks a part a keyed section lists. The caller checks
/// the framed blob against its ID: a key seals only the plaintext it sealed before.
pub fn regenerate(c: &CommitBlob, seals: &[SectionSeal]) -> Result<Envelope, Error> {
    let id = c.id();
    let mut sections = Vec::with_capacity(seals.len());
    for s in seals {
        let (ais, under, nonce, key) = match s {
            SectionSeal::Verbatim(sec) => {
                sections.push(sec.clone());
                continue;
            }
            SectionSeal::Keyed { ais, under, nonce, key } => (ais, under, nonce, key),
        };
        let parts = ais.iter().map(|ai| c.part(*ai).ok_or(Error::Malformed("a sealed part not held"))).collect::<Result<Vec<&Part>, Error>>()?;
        let mut pt = Vec::new();
        encode_parts(&parts, &mut pt);
        let ciphertext = osis_crypto::reseal_section(&id, key, nonce, &pt)?;
        sections.push(Section { ais: ais.clone(), under: *under, nonce: *nonce, ciphertext });
    }
    Ok(Envelope { header: c.header.clone(), sigs: c.sigs.clone(), sections })
}

/// Seals a commit's parts into sections, one per value of `section_of(ai)`, each under the secret
/// `secret_of(key, parts)` gives with the data key it is (none: the blob key). A section whose secret is not held (`None`) is left out, its parts
/// travelling in other copies; `extra` sections are copied verbatim, except one listing an aspect
/// a sealed part is on.
pub fn seal_commit<K: Ord + Clone>(c: &CommitBlob, section_of: impl Fn(usize) -> K, secret_of: impl FnMut(&K, &[usize]) -> Option<(Secret32, Option<KeyId>)>, extra: &[Section], rng: &mut dyn CryptoRng) -> Result<Envelope, Error> {
    Ok(seal_commit_keyed(c, section_of, secret_of, extra, rng)?.0)
}

/// `seal_commit`, with each section as a seal keeps it (`SectionSeal`, in the envelope's order):
/// those it sealed keyed, the `extra` ones verbatim.
pub fn seal_commit_keyed<K: Ord + Clone>(c: &CommitBlob, section_of: impl Fn(usize) -> K, mut secret_of: impl FnMut(&K, &[usize]) -> Option<(Secret32, Option<KeyId>)>, extra: &[Section], rng: &mut dyn CryptoRng) -> Result<(Envelope, Vec<SectionSeal>), Error> {
    let id = c.id();
    let mut by: BTreeMap<K, Vec<&Part>> = BTreeMap::new();
    for p in &c.parts {
        by.entry(section_of(p.ai)).or_default().push(p);
    }
    let mut sections = Vec::with_capacity(by.len() + extra.len());
    let mut own: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
    for (k, ps) in by {
        let ais: Vec<usize> = ps.iter().map(|p| p.ai).collect();
        let Some((secret, under)) = secret_of(&k, &ais) else { continue };
        own.extend(ais.iter().copied());
        let (sec, key) = Section::seal_keyed(&id, &ps, under, &secret, rng)?;
        let seal = SectionSeal::Keyed { ais: sec.ais.clone(), under: sec.under, nonce: sec.nonce, key };
        sections.push((sec, seal));
    }
    let mut seen = own.clone();
    for s in extra {
        if s.ais.iter().any(|a| own.contains(a)) {
            continue;
        }
        if s.ais.iter().any(|a| !seen.insert(*a)) {
            return Err(Error::Malformed("an aspect in two sections"));
        }
        sections.push((s.clone(), SectionSeal::Verbatim(s.clone())));
    }
    sections.sort_by_key(|(s, _)| s.ais.first().copied());
    let (sections, seals) = sections.into_iter().unzip();
    Ok((Envelope { header: c.header.clone(), sigs: c.sigs.clone(), sections }, seals))
}

/// `c`'s header alone, in no section.
pub fn seal_header_only(c: &CommitBlob) -> Envelope {
    Envelope { header: c.header.clone(), sigs: c.sigs.clone(), sections: Vec::new() }
}
