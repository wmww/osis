//! Destroying a thing (spec/history.md §11).

use super::Done;
use crate::engine::Engine;
use crate::error::Result;
use crate::Mutation;
use osis_base::Tid;

impl Engine {
    /// Destroys `t`, as an admin of it: a role commit of its own.
    pub fn destroy(&mut self, t: &Tid) -> Result<Done> {
        let mut m = Mutation::new();
        m.destroy(*t)?;
        let mut done = Done::default();
        done.add(self.commit(m)?);
        Ok(done)
    }
}
