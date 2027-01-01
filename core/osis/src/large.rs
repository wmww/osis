//! Large values (notes/api.md Reading; spec/data-model.md §6): a string or blob read as a
//! stream (`Read + Seek`, chunks fetched one at a time under the node lock, memory one chunk
//! plus the tree path), its payload length. A seek fetches nothing; the
//! next read fetches only the tree path to the chunk holding the position (tree nodes carry
//! lengths, spec/wire.md §6).

use crate::error::{Error, Result};
use crate::handle::Reads;
use crate::read::{At, ak_of};
use osis_base::{Ak, Link, Tid, Value};
use osis_schema::{Codec, Path};
use std::io::{Read, Seek, SeekFrom};

/// A string or blob of any size, read a piece at a time (`At::stream`), as it was when this was made. Where somebody replaces it
/// meanwhile, what was not read yet may be gone, and reading it fails: begin again. A seek to its end gives its length, and reads
/// nothing.
pub struct Stream {
    db: Reads,
    tid: Tid,
    src: Src,
    /// Payload length in bytes.
    pub(crate) len: u64,
    /// Payload bytes delivered (or skipped) so far.
    pos: u64,
    /// Chunks fetched from the tree, and the most bytes held at once (`internals::stream_work`).
    chunks: u64,
    held: usize,
}

enum Src {
    Inline(Vec<u8>),
    /// At the node of a client: where, its name there (`PIECE`), and `buf`, its bytes from payload byte `start` on.
    Far { ak: Ak, path: Path, of: Value, buf: Vec<u8>, start: u64 },
    /// `buf[at..]`: the unread rest of the current chunk, `buf` starting at canonical byte
    /// `start`; `head`: bytes of the string head.
    Tree { link: [u8; 32], reader: Box<osis_blob::TreeReader>, buf: Vec<u8>, start: u64, at: usize, head: u64 },
}

impl std::fmt::Debug for Stream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Stream({} of {} bytes)", self.pos, self.len)
    }
}

fn not_string() -> Error {
    Error::Invalid("not a string or blob".into())
}

fn tree_reader(link: Link) -> osis_blob::TreeReader {
    osis_blob::TreeReader::new(link, osis_blob::LargeParams::FORMAT.chunk.min)
}

impl Stream {
    fn open(db: &Reads, tid: Tid, v: Value) -> Result<Stream> {
        match v {
            Value::Str(s) => Ok(Stream { db: db.outside(), tid, len: s.len() as u64, held: s.len(), src: Src::Inline(s.into_bytes()), pos: 0, chunks: 0 }),
            Value::Bytes(b) => Ok(Stream { db: db.outside(), tid, len: b.len() as u64, held: b.len(), src: Src::Inline(b), pos: 0, chunks: 0 }),
            Value::Link(link) => {
                let id = link.blob.0;
                let mut reader = Box::new(tree_reader(*link));
                let (mut first, mut chunks) = (Vec::new(), 0);
                let (len, head) = loop {
                    if let Some((_, len, n)) = osis_blob::string_head(&first).map_err(|_| not_string())? {
                        break (len, n);
                    }
                    match db.shown()?.v.next_chunk(&tid, &mut reader)? {
                        Some(c) => first.extend(c),
                        None => return Err(not_string()),
                    }
                    chunks += 1;
                };
                let held = first.len() + reader.path_links() * std::mem::size_of::<Link>();
                let src = Src::Tree { link: id, reader, buf: first, start: 0, at: head, head: head as u64 };
                Ok(Stream { db: db.outside(), tid, len, src, pos: 0, chunks, held })
            }
            _ => Err(not_string()),
        }
    }

    /// Chunks fetched so far, and the most bytes of chunk and tree path held at once.
    pub(crate) fn work(&self) -> (u64, usize) {
        (self.chunks, self.held)
    }

    fn read_some(&mut self, out: &mut [u8]) -> Result<usize> {
        let left = usize::try_from(self.len.saturating_sub(self.pos)).unwrap_or(usize::MAX);
        let want = out.len().min(left);
        if want == 0 {
            return Ok(0);
        }
        let tid = self.tid;
        let n = match &mut self.src {
            Src::Inline(b) => {
                let start = usize::try_from(self.pos).unwrap_or(usize::MAX);
                let piece = b.get(start..start.saturating_add(want)).unwrap_or_default();
                out.get_mut(..piece.len()).unwrap_or_default().copy_from_slice(piece);
                piece.len()
            }
            Src::Far { ak, path, of, buf, start } => {
                if !(*start..*start + buf.len() as u64).contains(&self.pos) {
                    let args = (tid, ak.clone(), path.clone(), Some(of.clone()), self.pos);
                    let (_, _, b) = self.db.forward::<_, Option<Piece>>(crate::port::method::PIECE, args)?.ok_or_else(replaced)?;
                    (*buf, *start) = (bytes(b)?, self.pos);
                    self.chunks += 1;
                    self.held = self.held.max(buf.len());
                }
                let piece = buf.get((self.pos - *start) as usize..).unwrap_or_default();
                if piece.is_empty() {
                    return Err(Error::Invalid("the node gave nothing of it".into()));
                }
                let n = piece.len().min(want);
                out.get_mut(..n).unwrap_or_default().copy_from_slice(piece.get(..n).unwrap_or_default());
                n
            }
            Src::Tree { reader, buf, start, at, .. } => {
                while *at >= buf.len() {
                    match self.db.shown()?.v.next_chunk(&tid, reader)? {
                        Some(c) => {
                            *start += buf.len() as u64;
                            *buf = c;
                            *at = 0;
                            self.chunks += 1;
                            self.held = self.held.max(buf.len() + reader.path_links() * std::mem::size_of::<Link>());
                        }
                        None => return Err(Error::Storage("large value shorter than its head".into())),
                    }
                }
                let piece = buf.get(*at..).unwrap_or_default();
                let n = piece.len().min(want);
                out.get_mut(..n).unwrap_or_default().copy_from_slice(piece.get(..n).unwrap_or_default());
                *at += n;
                n
            }
        };
        self.pos += n as u64;
        Ok(n)
    }
}

/// What `PIECE` answers: the name of the value, its length, and bytes of it.
type Piece = (Value, u64, Value);

fn bytes(v: Value) -> Result<Vec<u8>> {
    if let Value::Bytes(b) = v { Ok(b) } else { Err(Error::Invalid("malformed piece".into())) }
}

fn replaced() -> Error {
    Error::Invalid("it was replaced meanwhile: read it from the start again".into())
}

impl Reads {
    /// The string or blob of a thing's aspect at `path`, from byte `at` on, as much as a reply of `limit` bytes takes (`PIECE`).
    pub(crate) fn piece(&self, t: Tid, ak: Ak, path: Path, of: Option<Value>, at: u64, limit: usize) -> Result<Option<Piece>> {
        let here = At { db: self, tid: t, key: osis_schema::Aspect::<Value>::read(ak, None), path };
        let Some(mut s) = here.stream()? else { return Ok(None) };
        let name = match &s.src {
            Src::Tree { link, .. } => Value::bytes(link),
            Src::Inline(b) => Value::bytes(&osis_base::hash::hash(b)),
            Src::Far { .. } => Value::bytes(&[]),
        };
        if of.is_some_and(|of| of != name) {
            return Err(replaced());
        }
        s.seek(SeekFrom::Start(at)).map_err(|e| Error::Invalid(e.to_string()))?;
        // (half of it: the rest is the message around it)
        let mut out = vec![0; (limit / 2).min(usize::try_from(s.len.saturating_sub(at)).unwrap_or(usize::MAX))];
        let mut n = 0;
        while let Some(rest) = out.get_mut(n..).filter(|r| !r.is_empty()) {
            match s.read_some(rest)? {
                0 => break,
                k => n += k,
            }
        }
        out.truncate(n);
        Ok(Some((name, s.len, Value::Bytes(out))))
    }
}

fn io(e: Error) -> std::io::Error {
    std::io::Error::other(e)
}

impl Read for Stream {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        self.read_some(out).map_err(io)
    }
}

impl Seek for Stream {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        }
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "seek before the start"))?;
        let target = target.min(self.len);
        if let Src::Tree { reader, buf, start, at, head, .. } = &mut self.src {
            let to = head.saturating_add(target);
            // inside the chunk held: just move; else restart the tree walk there
            if (*start..=*start + buf.len() as u64).contains(&to) {
                *at = (to - *start) as usize;
            } else {
                reader.seek(to);
                buf.clear();
                *start = to;
                *at = 0;
            }
        }
        self.pos = target;
        Ok(self.pos)
    }
}

impl<T: Codec> At<'_, T> {
    /// The string or blob here as a stream (`Read + Seek`), of any size. `None` when absent.
    pub fn stream(&self) -> Result<Option<Stream>> {
        let (db, tid, ak, at) = (self.db, self.tid, ak_of(&self.key)?, self.path.clone());
        if !db.has_store() {
            let first: Option<Piece> = db.forward(crate::port::method::PIECE, (tid, ak.clone(), at.clone(), None::<Value>, 0_u64))?;
            return first.map(|(of, len, b)| {
                let buf = bytes(b)?;
                Ok(Stream { db: db.outside(), tid, len, pos: 0, chunks: 1, held: buf.len(), src: Src::Far { ak, path: at, of, buf, start: 0 } })
            }).transpose();
        }
        if db.reading.is_some() {
            // the link, not the bytes: a change of the value is a new link, and one whose bytes are to come reads otherwise
            // once they are here
            let (name, ak, at) = (format!("raw {}", crate::read::value_key(tid, &ak, &at)), ak.clone(), at.clone());
            db.read_answer(|| name, crate::watch::digest, move |r| {
                let v = r.raw_at(tid, &ak, &at)?;
                let here = if let Some(Value::Link(l)) = &v { r.v.holds_blob(&l.blob)? } else { true };
                Ok((v, here))
            })?;
        }
        match db.read_local(|r| r.raw_at(tid, &ak, &at))? {
            Some(v) => Ok(Some(Stream::open(db, tid, v)?)),
            None => Ok(None),
        }
    }
}
