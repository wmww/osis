//! The registry of facets (notes/app.md Facet): the only list of them.

pub mod about;
pub mod add;
pub mod body;
pub mod fields;
pub mod look;
pub mod holds;
pub mod name;
pub mod places;

use crate::store::{Data, Reader};
use crate::view::{Facet, Offer};
use osis::{Result, Tid};

/// Kit's facets of core aspects, in the order they contribute to a summary (an app inserts its
/// own among them).
pub fn kit() -> [&'static dyn Facet; 8] {
    [&name::FACET, &holds::FACET, &body::FACET, &look::FACET, &places::FACET, &about::FACET, &fields::FACET, &add::FACET]
}

/// The offer with this id, of those for `t` (`None`: for a new thing).
pub fn offer(cx: &Reader, id: &str, t: Option<Tid>) -> Result<Option<Offer>> {
    for f in cx.registry.facets.iter() {
        if let Some(o) = f.offers(cx, t)?.into_iter().find(|o| o.id == id) {
            return Ok(Some(o));
        }
    }
    Ok(None)
}

/// A new thing through the offer `id`, opened on this node.
pub fn create(d: &Data, id: &str) -> Result<Tid> {
    let o = offer(d, id, None)?.ok_or_else(|| osis::Error::Invalid(format!("no offer {id}")))?;
    d.create_with(o.set)
}
