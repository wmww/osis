//! Thin clients (notes/client-port.md §1): a handle is a node with a store, or a thin client whose
//! every call goes to its one node (`port::client`), an unreachable node being that call's
//! `Network`. And the socket a node's own user's programs find it by.

use crate::error::{Error, Result};
use crate::handle::{Osis, Reads};
use crate::internals::{Opening, Place};
use crate::share::Address;
use std::path::Path;

/// The node to use, and as whom (`Osis::connect`).
#[derive(Clone, Debug)]
pub enum Login {
    /// The one whose data is in this directory, open in another program of this user with a `Net`: as that node itself.
    Store(std::path::PathBuf),
    /// The one at `at`, as the client whose `secret` this is (`core::CLIENTS`).
    Client {
        /// One of its `Osis::addresses`.
        at: Address,
        /// What proves who this client is.
        secret: crate::Secret,
    },
}

impl Login {
    /// Where to dial and the secret to show (none on a socket).
    fn parts(&self) -> Result<(Address, Option<crate::Secret>)> {
        match self {
            Login::Client { at, .. } if is_socket(&at.at.url) => Err(Error::Invalid(format!("{at}: not the address of a node elsewhere"))),
            Login::Client { at, secret } => Ok((at.clone(), Some(secret.clone()))),
            Login::Store(dir) => {
                let uid = osis_transport::unix::own_uid().map_err(|e| Error::Network(e.to_string()))?;
                Ok((Address { at: osis_blob::Address { url: socket_url(dir)?, key: osis_transport::unix::uid_key(uid) }, name: None }, None))
            }
        }
    }
}

/// Whether `url` names a unix socket.
pub(crate) fn is_socket(url: &str) -> bool {
    url.starts_with("unix://")
}

impl Reads {
    /// Whether this handle has a store of its own: `false` on a thin client (`connect`).
    pub(crate) fn has_store(&self) -> bool {
        self.inner.thin.get().is_none()
    }
}

impl Osis {
    /// A handle to a node that runs elsewhere, in another program or on another computer: every call goes to it, and what the
    /// handle does is done there. With that node out of reach each call fails `Network`, and goes again once it is back.
    /// `Invalid` where the node does not take the secret.
    ///
    /// The node sees all this does, and what it answers is taken on trust.
    pub async fn connect(login: &Login) -> Result<Osis> {
        Osis::connected(login, Default::default()).await
    }

    /// `connect`, its scratch node with `knobs`: in memory, dialing nothing, listening nowhere.
    pub(crate) async fn connected(login: &Login, knobs: crate::internals::Knobs) -> Result<Osis> {
        let (addr, secret) = login.parts()?;
        let mut o = Opening::new(Place::Memory(Default::default()), Some(crate::Net { listen: Vec::new(), dial: Vec::new(), lan: false }));
        o.knobs = crate::internals::Knobs { thin: true, no_listen: true, ..knobs };
        let db = Osis::made(o)?;
        let who = db.log_in(addr, secret).await?;
        let _ = db.inner.thin.set(who);
        Ok(db)
    }
}

/// The URL of the client socket of the store at `store`: a `unix://` path under
/// `$XDG_RUNTIME_DIR/osis/`, else `/tmp/osis-<uid>/` (made 0700 and checked), named by a hash
/// of the store's path. Where a node on that store listens for its own user's programs
/// and they find it (`Login::Store`).
pub fn socket_url(store: &Path) -> Result<String> {
    let path = socket_path_under(std::env::var_os("XDG_RUNTIME_DIR").as_deref().map(Path::new), store)?;
    Ok(osis_transport::unix::url_of(&path))
}

/// The socket path `socket_url` gives, under `runtime_dir` (`None`: `/tmp/osis-<uid>/`).
pub fn socket_path_under(runtime_dir: Option<&Path>, store: &Path) -> Result<std::path::PathBuf> {
    let uid = osis_transport::unix::own_uid().map_err(|e| Error::Storage(e.to_string()))?;
    let dir = match runtime_dir.filter(|d| !d.as_os_str().is_empty()) {
        Some(d) => d.join("osis"),
        None => std::path::PathBuf::from(format!("/tmp/osis-{uid}")),
    };
    socket_dir(&dir, uid)?;
    let abs = std::fs::canonicalize(store).or_else(|_| std::path::absolute(store)).map_err(|e| Error::Storage(e.to_string()))?;
    let h = osis_base::hash::hash(abs.as_os_str().as_encoded_bytes());
    let name: String = h.iter().take(8).map(|b| format!("{b:02x}")).collect();
    let sock = dir.join(format!("{name}.sock"));
    if sock.as_os_str().len() > osis_transport::unix::MAX_PATH {
        return Err(Error::Storage(format!("{}: too long a path for a socket", sock.display())));
    }
    Ok(sock)
}

/// Makes `dir` 0700 if missing, then checks it is a directory of `uid`'s, mode 0700, not a
/// symlink; refuses it otherwise (another user's or a planted directory).
pub fn socket_dir(dir: &Path, uid: u32) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let mut b = std::fs::DirBuilder::new();
    b.mode(0o700);
    match b.create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(Error::Storage(format!("{}: {e}", dir.display()))),
    }
    let m = std::fs::symlink_metadata(dir).map_err(|e| Error::Storage(format!("{}: {e}", dir.display())))?;
    if m.file_type().is_symlink() || !m.is_dir() || m.uid() != uid || m.mode() & 0o777 != 0o700 {
        return Err(Error::Storage(format!("{}: not a directory of this user's with mode 0700", dir.display())));
    }
    Ok(())
}
