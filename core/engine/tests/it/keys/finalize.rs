//! Grants that end by their `until` (spec/permissions.md §2.3 Finalize, spec/keys.md §4, §5): keys read no clock, so
//! whoever writes next removes the ended grant first, and the key it writes under is shut to who had it.

use super::*;
use osis_base::Time;

const HOUR: u64 = 3_600_000;

impl World {
    /// Node `by` grants, for an hour from now, and tells.
    fn grants_for_an_hour(&mut self, by: usize, on: &str, to: &str, role: Role) {
        let (t, a) = (self.things[on], self.actor(to));
        let until = Time(self.nodes[by].engine.wall().0 + HOUR);
        let pass = self.nodes[by].engine.open_pass();
        self.show(by, a.thing().unwrap());
        self.nodes[by].engine.grant(&t, a, &ct::Grant { until: Some(until), ..grant(role) }).unwrap();
        self.nodes[by].engine.close_pass(pass).unwrap();
        self.tell();
    }

    fn passes(&mut self, ms: u64) {
        self.nodes.iter_mut().for_each(|p| {
            p.clock.advance(ms);
            p.tick().unwrap();
        });
    }

    fn on_roster(&self, i: usize, on: &str, who: &str) -> bool {
        self.nodes[i].engine.roster(&self.things[on]).contains_key(&self.actor(who))
    }
}

/// `t`, which node 3 writes and node 1 was given `role` on for an hour; node 2 is a reader for good.
fn timed(role: Role) -> World {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.grants(0, "t", "#3", Write);
    w.grants(0, "t", "#2", Read);
    w.grants_for_an_hour(0, "t", "#1", role);
    let c = w.writes(3, "t", "before").unwrap();
    w.tell();
    assert!(w.hears(1, &c) && w.hears(2, &c));
    w
}

#[test]
fn a_writer_shuts_out_a_reader_whose_time_is_up() {
    let mut w = timed(Read);
    w.passes(2 * HOUR);
    let c = w.writes(3, "t", "after").unwrap();
    w.tell();
    assert!(!w.hears(1, &c), "the ended reader opens it");
    for i in [0, 2, 3] {
        assert_eq!(w.reads(i, "t").as_deref(), Some("after"), "node {i}");
        assert!(!w.on_roster(i, "t", "#1"), "node {i}");
    }
}

// Two writers at once, neither hearing the other: one roster, and one reading, after.
#[test]
fn two_finalize_at_once() {
    let mut w = timed(Read);
    w.passes(2 * HOUR);
    let (a, b) = (w.writes(3, "t", "by three").unwrap(), w.writes(0, "t", "by zero").unwrap());
    w.tell();
    assert!(!w.hears(1, &a) && !w.hears(1, &b));
    let c = w.writes(3, "t", "later").unwrap();
    w.tell();
    assert!(!w.hears(1, &c));
    for i in [0, 2, 3] {
        assert_eq!(w.reads(i, "t").as_deref(), Some("later"), "node {i}");
    }
}

// A renewal made before a writer that had not heard it finalizes wins: the reader stays, and opens what follows.
#[test]
fn a_renewal_outlives_a_finalize_that_had_not_heard_it() {
    let mut w = timed(Read);
    w.passes(HOUR - 60_000);
    let (t, a) = (w.things["t"], w.actor("#1"));
    let until = Time(w.nodes[0].engine.wall().0 + 9 * HOUR);
    w.nodes[0].engine.grant(&t, a, &ct::Grant { until: Some(until), ..grant(Read) }).unwrap();
    w.passes(HOUR);
    w.writes(3, "t", "unheard").unwrap();
    w.tell();
    let c = w.writes(3, "t", "later").unwrap();
    w.tell();
    assert!(w.on_roster(0, "t", "#1") && w.hears(1, &c));
    assert_eq!(w.reads(1, "t").as_deref(), Some("later"));
}

// An ended admin's grant is an admin's to remove: a writer's next write does not, an admin's does.
#[test]
fn an_ended_admin_is_an_admins_to_remove() {
    let mut w = timed(Admin);
    w.passes(2 * HOUR);
    let _ = w.writes(3, "t", "by a writer");
    let c = w.writes(0, "t", "by an admin").unwrap();
    w.tell();
    assert!(!w.hears(1, &c));
    let c = w.writes(3, "t", "later").unwrap();
    w.tell();
    assert!(!w.hears(1, &c));
    assert_eq!(w.reads(2, "t").as_deref(), Some("later"));
}

// spec/permissions.md §2.3 Finalize: shaped as one, of a grant that has not ended or of an admin's by a writer, it takes
// nobody's role, then or once the grant ends.
#[test]
fn a_finalize_of_what_has_not_ended() {
    for (who, role) in [("#2", Read), ("#1", Read), ("#0", Admin)] {
        let mut w = timed(Read);
        w.signs(3, "t", &[who], false, false, &[(who, None)], &["roles.0"]);
        w.note();
        w.tell();
        for i in [0, 2, 3] {
            assert_eq!(w.role(i, "t", who), Some(role), "{who} at node {i}");
        }
        let c = w.writes(3, "t", "on").unwrap();
        w.tell();
        assert!(w.hears(1, &c) && w.hears(2, &c));
        assert_eq!(w.reads(0, "t").as_deref(), Some("on"));
        // the true one still goes through
        w.passes(2 * HOUR);
        let c = w.writes(3, "t", "after").unwrap();
        w.tell();
        assert!(!w.hears(1, &c) && w.hears(2, &c) && !w.on_roster(0, "t", "#1"));
    }
}
