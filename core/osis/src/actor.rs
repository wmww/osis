//! Who may hold a role (vision/abstract-model.md, Permissions): `Actor` names one, and `KeyActor`
//! is a key actor as its owner shows it to be granted a role.

use crate::error::{Error, Result};
use osis_base::{Actor, ActorKeys, KEM_KEY_LEN, Tid, base64url};
use osis_crypto::Secret32;

const SHOWN: &str = "osis://key-actor/";
const SECRET: &str = "osis://key-secret/";

/// A key actor's public half: an actor that is a key pair instead of a thing, such as a backup
/// kept on paper (`KeySecret`). It holds no secret; its text form is what `Osis::grant` needs to
/// grant a key actor a role for the first time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyActor(pub(crate) ActorKeys);

impl KeyActor {
    /// What names it in `Osis::grants` and `Osis::actors`.
    pub fn actor(&self) -> Actor {
        Actor::Key(self.0.id())
    }
}

impl std::fmt::Display for KeyActor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{SHOWN}{}", base64url::encode(&[&self.0.sign, self.0.kem()].concat()))
    }
}

impl std::str::FromStr for KeyActor {
    type Err = Error;
    fn from_str(s: &str) -> Result<KeyActor> {
        let keys = s.trim().strip_prefix(SHOWN).and_then(base64url::decode).and_then(|b| {
            let (sign, kem) = b.split_first_chunk::<32>()?;
            Some(ActorKeys::new(*sign, <[u8; KEM_KEY_LEN]>::try_from(kem).ok()?))
        });
        keys.map(KeyActor).ok_or_else(|| Error::Invalid("malformed key actor".into()))
    }
}

/// The secret of a key actor: whoever holds it is that actor. Its text form (`Display`, `FromStr`)
/// is short enough to write down. `Debug` is redacted; zeroized on drop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeySecret(Secret32);

impl KeySecret {
    /// A new key actor's.
    pub fn generate() -> KeySecret {
        KeySecret(Secret32::random(&mut osis_crypto::OsRng))
    }

    /// The key actor it is the secret of.
    pub fn key_actor(&self) -> KeyActor {
        KeyActor(osis_crypto::KeyActor::from_seed(&self.0).keys().clone())
    }
}

impl std::fmt::Display for KeySecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{SECRET}{}", base64url::encode(self.0.expose()))
    }
}

impl std::str::FromStr for KeySecret {
    type Err = Error;
    fn from_str(s: &str) -> Result<KeySecret> {
        let b = s.trim().strip_prefix(SECRET).and_then(base64url::decode).and_then(|b| <[u8; 32]>::try_from(b).ok());
        b.map(|b| KeySecret(Secret32::from_bytes(b))).ok_or_else(|| Error::Invalid("malformed key secret".into()))
    }
}

/// Whom `Osis::grant` gives a role: an actor known here (a `Tid`, an `Actor`), or a `KeyActor`,
/// which needs to be known nowhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grantee {
    pub(crate) actor: Actor,
    pub(crate) keys: Option<ActorKeys>,
}

impl From<Actor> for Grantee {
    fn from(actor: Actor) -> Grantee {
        Grantee { actor, keys: None }
    }
}

impl From<Tid> for Grantee {
    fn from(t: Tid) -> Grantee {
        Actor::Thing(t).into()
    }
}

impl From<&KeyActor> for Grantee {
    fn from(k: &KeyActor) -> Grantee {
        Grantee { actor: k.actor(), keys: Some(k.0.clone()) }
    }
}
