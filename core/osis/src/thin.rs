//! Thin clients (notes/client-port.md §1): a handle is a node with a store, or a thin client whose
//! every call goes to its one node (`port::client`), an unreachable node being that call's
//! `Network`. And the socket a node's own user's programs find it by.

use crate::error::{Error, Result};
use crate::handle::{AppConfig, Osis, ReadOnly};
use crate::share::Address;
use std::path::Path;

/// How to log in to a node (`Osis::connect`), and as what.
#[derive(Clone, Debug)]
pub enum NodeLogin {
    /// At `addr`, as the client `secret` proves (`Osis::add_client`): the node says which actor
    /// that makes it (`Osis::author`).
    Client {
        /// Where the node is.
        addr: Address,
        /// What proves who this client is.
        secret: crate::ClientSecret,
    },
    /// On a `unix://` URL the node listens at (`Osis::listen`), as the node itself: the kernel
    /// lets in only processes of the node's own user.
    Socket(crate::Url),
}

impl NodeLogin {
    /// Where to dial and the secret to show (none on a socket).
    fn parts(&self) -> Result<(Address, Option<crate::ClientSecret>)> {
        match self {
            NodeLogin::Client { addr, .. } if is_socket(&addr.at.url) => Err(Error::Invalid(format!("{addr}: a socket takes no secret (NodeLogin::Socket)"))),
            NodeLogin::Client { addr, secret } => Ok((addr.clone(), Some(secret.clone()))),
            NodeLogin::Socket(url) if !is_socket(&url.0) => Err(Error::Invalid(format!("{url}: not a unix:// URL"))),
            NodeLogin::Socket(url) => {
                let uid = osis_transport::unix::own_uid().map_err(|e| Error::Network(e.to_string()))?;
                Ok((Address { at: osis_blob::Address { url: url.0.clone(), key: osis_transport::unix::uid_key(uid) }, name: None }, None))
            }
        }
    }
}

/// Whether `url` names a unix socket.
pub(crate) fn is_socket(url: &str) -> bool {
    url.starts_with("unix://")
}

impl ReadOnly {
    /// Whether this handle has a store of its own: `false` on a thin client (`connect`).
    pub fn has_store(&self) -> bool {
        self.inner.thin.get().is_none()
    }

    /// `Unsupported` on a thin client: `what` needs this process to be the node.
    pub(crate) fn local(&self, what: &str) -> Result<()> {
        if self.has_store() { Ok(()) } else { Err(Error::Unsupported(format!("{what}: not through a connection to a node"))) }
    }
}

/// The scratch node a thin client stands on: in memory, dialing nothing, listening nowhere.
fn scratch(mut cfg: AppConfig) -> Result<Osis> {
    cfg.internals.thin = true;
    let runtime = if cfg.internals.net.is_some() {
        crate::Runtime::None
    } else {
        match tokio::runtime::Handle::try_current() {
            Ok(h) if h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => crate::Runtime::Tokio(h),
            _ => crate::Runtime::Own,
        }
    };
    let mut c = crate::Config { app: cfg, runtime, dial: Vec::new(), lan: crate::Lan::Off };
    c.app.internals.no_listen = true;
    Osis::create(crate::Store::Memory(crate::MemStore::new()), c)
}

impl Osis {
    /// Makes a thin client of the node `login` names: every call goes to it, as the actor the login
    /// makes this program act as (`author()`). The login's address pins the node's key.
    pub async fn connect(login: &NodeLogin, cfg: AppConfig) -> Result<Osis> {
        let (addr, secret) = login.parts()?;
        let db = scratch(cfg)?;
        let who = db.log_in(addr, secret).await?;
        let _ = db.inner.thin.set(who);
        Ok(db)
    }
}

/// The URL of the client socket of the store at `store`: a `unix://` path under
/// `$XDG_RUNTIME_DIR/osis/`, else `/tmp/osis-<uid>/` (made 0700 and checked), named by a hash
/// of the store's path. Where a node on that store listens for its own user's programs
/// (`Osis::listen`) and they find it (`NodeLogin::Socket`).
pub fn socket_url(store: &Path) -> Result<crate::Url> {
    let path = socket_path_under(std::env::var_os("XDG_RUNTIME_DIR").as_deref().map(Path::new), store)?;
    osis_transport::unix::url_of(&path).parse()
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
