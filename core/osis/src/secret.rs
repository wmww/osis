//! `Secret`: what proves who a client is (notes/client-port.md §3). The node keeps only its hash (`core::CLIENTS`).

use crate::error::{Error, Result};
use osis_base::hex;
use osis_crypto::Secret32;

/// What a client shows its node (`Login::Client`): whoever holds it is that client. Its text form (`Display`, `FromStr`) is
/// for handing it over, `Debug` shows nothing of it, and it is wiped from memory as it drops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Secret(pub(crate) Secret32);

impl Secret {
    /// A new one, which nobody can guess.
    pub fn random() -> Secret {
        Secret(Secret32::random(&mut osis_crypto::OsRng))
    }

    /// What the node keeps to know it by (`core::Client::secret_hash`).
    pub fn hash(&self) -> [u8; 32] {
        osis_base::hash::hash(self.0.expose())
    }
}

impl std::fmt::Display for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&hex::encode(self.0.expose()))
    }
}

impl std::str::FromStr for Secret {
    type Err = Error;
    fn from_str(s: &str) -> Result<Secret> {
        let b = hex::decode(s.trim()).and_then(|b| <[u8; 32]>::try_from(b).ok());
        b.map(|b| Secret(Secret32::from_bytes(b))).ok_or_else(|| Error::Invalid("not a client's secret".into()))
    }
}
