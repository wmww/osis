//! Who may hold a role (vision/abstract-model.md, Permissions): `Actor` names one, and `KeyActor`
//! is a key actor as its owner shows it to be granted a role.

use crate::error::{Error, Result};
use osis_base::{Actor, ActorKeys, KEM_KEY_LEN, SIGN_KEY_LEN, Tid, base64url};

const SHOWN: &str = "osis://key-actor/";

/// A key actor: an actor that is a key pair instead of a thing, shown by its public half. Its text
/// form is what `Osis::grant` needs to grant one a role for the first time.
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
        write!(f, "{SHOWN}{}", base64url::encode(&[self.0.sign(), self.0.kem()].concat()))
    }
}

impl std::str::FromStr for KeyActor {
    type Err = Error;
    fn from_str(s: &str) -> Result<KeyActor> {
        let keys = s.trim().strip_prefix(SHOWN).and_then(base64url::decode).and_then(|b| {
            let (sign, kem) = b.split_first_chunk::<SIGN_KEY_LEN>()?;
            Some(ActorKeys::new(*sign, <[u8; KEM_KEY_LEN]>::try_from(kem).ok()?))
        });
        keys.map(KeyActor).ok_or_else(|| Error::Invalid("malformed key actor".into()))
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
