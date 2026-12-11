//! An own self-removal and when it binds its author's node (spec/keys.md §15 Own
//! self-removal): a holder X of T leaves T by a self-removal made by a node M through a path to X;
//! every node whose own things administer X (M and every other node holding admin on X) judges T's keys as
//! though the commit were not applied until it is **out** there, then drops T if it lost it.
//! Findings: notes/accounts.md, Models.
//!
//! The world: nodes N1, N2 (A's admins or writer, or N2 outside A), B (holding a role on G) and O (T's
//! admin, staying, or absent); things A (the account), G (a thing A may administer) and T; grants
//! as `Grants`; X is A or G, and may be T's mint admin (`derived`: T's epochs derive from X's, and
//! X's grant is T's record grant); M a node holding admin on X. Roles are effective roles (the most
//! over paths, the least along one). T's current epoch e is boxed to its holders before the leave,
//! so every node holding read on T then opens it.
//!
//! The leave spreads by syncs between nodes sharing T's unit: both hold T and have not dropped it,
//! neither judges T's keys with the leave applied while the other holds no role on T by it, unless
//! it may rotate T (those staying share the unit with a leaver no more, but a rotator's rotation
//! ends the leaver's open there, served up to it: the leave is served before it), and each has a
//! current epoch of T to open it by.
//! An own node judging with the leave applied that may not rotate T has no current epoch where T's
//! epochs derive from X's (the record grant is gone; spec/keys.md §9 Established and current).
//! Two syncing nodes each see the other hold the leave. Out at a node holding it: a peer that
//! counts holds it (held elsewhere), or none is to be waited for (no peer that counts shares the
//! unit with it); and every leaving peer still sharing the unit holds it. A leaver dropping T closes
//! its unit at every peer. A node losing T by a leave that is not its own drops T by the sync it
//! learns it in (a complete pass); whether it can still open T's unit is not modelled (only an own
//! node's current epochs are). After the schedule (up to
//! 3 syncs, 6 in random worlds) every pair syncs, in turn, until nothing moves.
//!
//! Rules (`LeaveRules`): `spec`; each control drops one clause. Properties:
//! - `content`: what J writes on T after the leave, under e, opens only for the nodes holding T
//!   after it, and J (a node that may rotate is bound at once: it rotates first);
//! - `log`: J can log the leave under T's units: it judges T unapplied (a current epoch), or it may
//!   rotate;
//! - `lost`: once every node losing T by the leave has dropped T, a node keeping T holds the leave;
//! - `told`: at the end, every node losing T by the leave has dropped T (none is left holding T
//!   unaware, or aware and never out);
//! - `ends`: at the end, every own node keeping T that holds the leave is out.

use crate::{each_world, Findings, Rng, Role};

pub const N1: usize = 0;
pub const N2: usize = 1;
pub const B: usize = 2;
pub const O: usize = 3;
pub const NODES: usize = 4;
pub const A: usize = 0;
pub const G: usize = 1;

/// The grants: N1 admin on A; N2 on A; A and B on G; A, G, N1 and B on T; O admin on T or absent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grants {
    pub n2_a: Role,
    pub a_g: Role,
    pub b_g: Role,
    pub a_t: Role,
    pub g_t: Role,
    pub n1_t: Role,
    pub b_t: Role,
    pub o: bool,
}

#[derive(Clone, Debug)]
pub struct LeaveWorld {
    pub g: Grants,
    /// The holder leaving T (A or G), whether T is minted with it, the node making the leave, the
    /// node judging.
    pub x: usize,
    pub derived: bool,
    pub m: usize,
    pub j: usize,
    /// Pairs of nodes syncing T, in order.
    pub syncs: Vec<(usize, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeaveRules {
    /// A node that may rotate is bound at once (control `-rotating`: every own node waits).
    pub may_not_rotate: bool,
    /// A peer counts for held elsewhere only where it holds T with the leave applied (control
    /// `-any-source`).
    pub staying_sources: bool,
    /// Out waits for every leaving peer sharing the unit (control `-held-bar`: held elsewhere
    /// alone).
    pub leavers: bool,
    /// Out where no peer is to be waited for (control `-no-idle`: a peer must hold it).
    pub idle: bool,
    /// Keys are judged unapplied until out (control `-two-bars`: only until held elsewhere, while
    /// the drop waits for out; control `-no-wait`: bound at once).
    pub keys: Keys,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Keys {
    Out,
    HeldElsewhere,
    Applied,
}

impl LeaveRules {
    pub fn spec() -> LeaveRules {
        LeaveRules { may_not_rotate: true, staying_sources: true, leavers: true, idle: true, keys: Keys::Out }
    }
    pub fn named(mode: &str) -> Option<LeaveRules> {
        let f = LeaveRules::spec();
        let rest = mode.strip_prefix("leave").unwrap_or(mode);
        Some(match rest.strip_prefix("-exh").unwrap_or(rest) {
            "" => f,
            "-rotating" => LeaveRules { may_not_rotate: false, ..f },
            "-any-source" => LeaveRules { staying_sources: false, ..f },
            "-held-bar" => LeaveRules { leavers: false, ..f },
            "-no-idle" => LeaveRules { idle: false, ..f },
            "-two-bars" => LeaveRules { keys: Keys::HeldElsewhere, ..f },
            "-no-wait" => LeaveRules { keys: Keys::Applied, ..f },
            _ => return None,
        })
    }
}

/// A node's role on A, on G and on T (with X's grant on T or without it, after the leave).
pub fn roles(g: &Grants, n: usize, left: Option<usize>) -> [Role; 3] {
    let on_a = match n {
        N1 => Role::Admin,
        N2 => g.n2_a,
        _ => Role::None,
    };
    let on_g = on_a.min(g.a_g).max(if n == B { g.b_g } else { Role::None });
    let (a_t, g_t) = (if left == Some(A) { Role::None } else { g.a_t }, if left == Some(G) { Role::None } else { g.g_t });
    let direct = match n {
        N1 => g.n1_t,
        B => g.b_t,
        O if g.o => Role::Admin,
        _ => Role::None,
    };
    [on_a, on_g, direct.max(on_a.min(a_t)).max(on_g.min(g_t))]
}

pub type LeaveStats = Findings<LeaveWorld>;

/// The nodes as the leave spreads.
struct Spread<'a> {
    w: &'a LeaveWorld,
    r: LeaveRules,
    holds: [bool; NODES],
    dropped: [bool; NODES],
    /// `seen[n][p]`: n saw p hold the leave.
    seen: [[bool; NODES]; NODES],
    /// Held elsewhere at n: a peer that counts was seen holding it.
    elsewhere: [bool; NODES],
    out: [bool; NODES],
}

impl Spread<'_> {
    fn before(&self, n: usize) -> [Role; 3] {
        roles(&self.w.g, n, None)
    }
    fn after(&self, n: usize) -> [Role; 3] {
        roles(&self.w.g, n, Some(self.w.x))
    }
    fn held(&self, n: usize) -> bool {
        self.before(n)[2] >= Role::Read
    }
    fn stays(&self, n: usize) -> bool {
        self.after(n)[2] >= Role::Read
    }
    fn loses(&self, n: usize) -> bool {
        self.held(n) && !self.stays(n)
    }
    fn own(&self, n: usize) -> bool {
        self.before(n)[self.w.x] == Role::Admin
    }
    fn may_rotate(&self, n: usize) -> bool {
        self.after(n)[2] >= Role::Write
    }
    fn live(&self, n: usize) -> bool {
        self.held(n) && !self.dropped[n]
    }
    fn counts(&self, p: usize) -> bool {
        !self.r.staying_sources || self.stays(p)
    }
    /// n judges T's keys with the leave applied.
    fn applied(&self, n: usize) -> bool {
        if !self.holds[n] {
            return false;
        }
        if !self.own(n) || self.r.may_not_rotate && self.may_rotate(n) {
            return true;
        }
        match self.r.keys {
            Keys::Out => self.out[n],
            Keys::HeldElsewhere => self.elsewhere[n] || self.out[n],
            Keys::Applied => true,
        }
    }
    /// n has a current epoch of T.
    fn current(&self, n: usize) -> bool {
        !(self.w.derived && self.own(n) && self.applied(n) && !self.may_rotate(n))
    }
    /// n shares T's unit with p.
    fn shares(&self, n: usize, p: usize) -> bool {
        self.live(n) && self.live(p) && self.current(n) && !(self.applied(n) && self.stays(n) && !self.may_rotate(n) && !self.stays(p))
    }
    /// Each node's out and drops, until nothing moves (a leaver dropping T closes its unit at
    /// every peer, which then waits for it no more).
    fn settle(&mut self) {
        loop {
            let was = (self.out, self.dropped);
            for n in 0..NODES {
                if !self.holds[n] || self.out[n] || !self.own(n) {
                    continue;
                }
                let none_waited = self.r.idle && !(0..NODES).any(|p| p != n && self.counts(p) && self.shares(n, p) && self.shares(p, n));
                let leavers = !self.r.leavers || (0..NODES).all(|p| p == n || !self.loses(p) || !self.live(p) || self.seen[n][p]);
                if (self.elsewhere[n] || none_waited) && leavers {
                    self.out[n] = true;
                }
            }
            for n in 0..NODES {
                if self.out[n] && self.loses(n) {
                    self.dropped[n] = true;
                }
            }
            if was == (self.out, self.dropped) {
                return;
            }
        }
    }
    fn sync(&mut self, u: usize, v: usize) -> bool {
        if !self.shares(u, v) || !self.shares(v, u) || !(self.holds[u] || self.holds[v]) {
            return false;
        }
        let was = (self.holds, self.dropped, self.out, self.elsewhere, self.seen);
        for (a, b) in [(u, v), (v, u)] {
            self.holds[a] = true;
            // a node losing T by a leave not its own drops it by the pass it learnt it in
            if self.loses(a) && !self.own(a) {
                self.dropped[a] = true;
            }
            self.seen[a][b] = true;
            if self.counts(b) {
                self.elsewhere[a] = true;
            }
        }
        self.settle();
        was != (self.holds, self.dropped, self.out, self.elsewhere, self.seen)
    }
}

pub fn leave_check(lw: &LeaveWorld, r: LeaveRules, st: &mut LeaveStats) {
    let (g, x, m, j) = (&lw.g, lw.x, lw.m, lw.j);
    let before = |n: usize| roles(g, n, None);
    let after = |n: usize| roles(g, n, Some(x));
    // a world: X holds a role on T (its record grant: admin), M administers X
    let x_t = if x == A { g.a_t } else { g.g_t };
    if x_t == Role::None || lw.derived && x_t != Role::Admin || before(m)[x] != Role::Admin {
        return;
    }
    st.worlds += 1;
    let mut fails = vec![];
    // J's own things administer X: the leave is its own (whichever node made it)
    let own = before(j)[x] == Role::Admin;
    let writes = after(j)[2] >= Role::Write;
    let waits = own && !(r.may_not_rotate && writes) && r.keys != Keys::Applied;
    if own {
        st.count("own", 1);
        // content: J writes under e while it waits (one that may rotate rotates first)
        if writes && waits {
            let leak: Vec<usize> = (0..NODES).filter(|&n| n != j && before(n)[2] >= Role::Read && after(n)[2] < Role::Read).collect();
            if !leak.is_empty() {
                fails.push(format!("content: J {j} writes T under e after X {x} left; nodes {leak:?} hold T no more and open it"));
            }
        }
        // log: J logs it under a current epoch: judged unapplied, or its own rotation's
        if !writes && !waits {
            fails.push(format!("log: J {j} may not rotate T and its leave blocks every epoch of T: it cannot log it"));
        }
    }
    if j == m {
        let mut s = Spread { w: lw, r, holds: [false; NODES], dropped: [false; NODES], seen: [[false; NODES]; NODES], elsewhere: [false; NODES], out: [false; NODES] };
        s.holds[m] = true;
        s.settle();
        let lost = |s: &Spread| {
            let all = (0..NODES).filter(|&n| s.loses(n)).all(|n| s.dropped[n]);
            all && (0..NODES).any(|n| s.stays(n)) && !(0..NODES).any(|n| s.stays(n) && s.holds[n])
        };
        let mut lost_at = None;
        for &(u, v) in &lw.syncs {
            s.sync(u, v);
            if lost_at.is_none() && lost(&s) {
                lost_at = Some((u, v));
            }
        }
        while PAIRS.iter().fold(false, |moved, &(u, v)| s.sync(u, v) | moved) {}
        if lost_at.is_some() || lost(&s) {
            fails.push(format!("lost: every node leaving T dropped it; no node keeping T holds the leave (syncs {:?})", lw.syncs));
        }
        let untold: Vec<usize> = (0..NODES).filter(|&n| s.loses(n) && !s.dropped[n]).collect();
        if !untold.is_empty() {
            fails.push(format!("told: nodes {untold:?} leaving T never drop it (holding the leave: {:?}; syncs {:?})", s.holds, lw.syncs));
        }
        let waiting: Vec<usize> = (0..NODES).filter(|&n| s.own(n) && s.stays(n) && s.holds[n] && !s.out[n]).collect();
        if !waiting.is_empty() {
            fails.push(format!("ends: own nodes {waiting:?} keeping T hold the leave and never see it out (syncs {:?})", lw.syncs));
        }
    }
    st.failed(fails, lw);
}

const ROLES: [Role; 4] = [Role::None, Role::Read, Role::Write, Role::Admin];

fn grants(mut k: usize) -> (Grants, usize) {
    let mut take = |n: usize| {
        let d = k % n;
        k /= n;
        d
    };
    let g = Grants {
        n2_a: [Role::None, Role::Write, Role::Admin][take(3)],
        a_g: [Role::None, Role::Write, Role::Admin][take(3)],
        b_g: [Role::None, Role::Write, Role::Admin][take(3)],
        a_t: ROLES[take(4)],
        g_t: ROLES[take(4)],
        n1_t: [Role::None, Role::Write][take(2)],
        b_t: [Role::None, Role::Read][take(2)],
        o: take(2) == 0,
    };
    (g, k)
}

pub const GRANTS: usize = 3 * 3 * 3 * 4 * 4 * 2 * 2 * 2;
pub const PAIRS: [(usize, usize); 6] = [(N1, N2), (N1, B), (N1, O), (N2, B), (N2, O), (B, O)];
/// The family: every grant set, X, derived, M and J, and every sync schedule of up to 3 syncs.
pub const SCHEDULES: usize = 1 + 6 + 36 + 216;
pub const LEAVE_FAMILY: usize = GRANTS * 2 * 2 * 4 * 4 * SCHEDULES;

pub fn leave_family(k: usize) -> LeaveWorld {
    let (g, mut k) = grants(k);
    let mut take = |n: usize| {
        let d = k % n;
        k /= n;
        d
    };
    let x = [A, G][take(2)];
    let derived = take(2) == 1;
    let m = take(4);
    let j = take(4);
    let mut s = take(SCHEDULES);
    let mut syncs = vec![];
    let len = if s == 0 { 0 } else if s < 7 { 1 } else if s < 43 { 2 } else { 3 };
    s -= [0, 1, 7, 43][len];
    for _ in 0..len {
        syncs.push(PAIRS[s % 6]);
        s /= 6;
    }
    LeaveWorld { g, x, derived, m, j, syncs }
}

pub fn random_leave_world(rng: &mut Rng) -> LeaveWorld {
    let (g, _) = grants(rng.below(GRANTS));
    let syncs = (0..rng.below(7)).map(|_| PAIRS[rng.below(6)]).collect();
    LeaveWorld { g, x: [A, G][rng.below(2)], derived: rng.below(2) == 1, m: rng.below(4), j: rng.below(4), syncs }
}

pub fn leave_run(samples: u64, mode: &str) -> u64 {
    let Some(r) = LeaveRules::named(mode) else {
        eprintln!("unknown mode {mode}");
        return 1;
    };
    let st: LeaveStats = if mode.starts_with("leave-exh") {
        crate::family_on_every_core(LEAVE_FAMILY, samples.max(1) as usize, |k, st: &mut LeaveStats| leave_check(&leave_family(k), r, st))
    } else {
        each_world(0x1ea7e, 0..samples, |rng, st: &mut LeaveStats| leave_check(&random_leave_world(rng), r, st))
    };
    st.print(mode);
    for (f, w) in &st.fail {
        println!("{f}\n  world: {w:?}");
    }
    st.failures
}

#[cfg(test)]
mod tests {
    use super::*;
    use Role::{Admin, None as Gone, Read, Write};

    fn world(g: Grants, x: usize, derived: bool, m: usize, syncs: Vec<(usize, usize)>) -> LeaveWorld {
        LeaveWorld { g, x, derived, m, j: m, syncs }
    }

    fn kinds(w: &LeaveWorld, mode: &str) -> Vec<String> {
        let mut st = LeaveStats::default();
        leave_check(w, LeaveRules::named(mode).unwrap(), &mut st);
        assert_eq!(st.worlds, 1);
        st.kinds.keys().cloned().collect()
    }

    const PLAIN: Grants = Grants { n2_a: Admin, a_g: Gone, b_g: Gone, a_t: Read, g_t: Gone, n1_t: Gone, b_t: Gone, o: true };

    /// A leaves T; N1 also writes T directly. Waiting, N1 would go on writing under T's epoch,
    /// which N2 (A's other node, holding T only through A) opens.
    #[test]
    fn a_leaver_that_may_rotate_rotates_first() {
        let w = world(Grants { a_t: Write, n1_t: Write, ..PLAIN }, A, false, N1, vec![]);
        assert_eq!(kinds(&w, "leave-rotating"), ["content"]);
        assert!(kinds(&w, "leave").is_empty());
    }

    /// A leaves T; N1 makes it and syncs with N2 alone: each sees the other hold it and drops T,
    /// and O never gets the leave. Counting only a peer keeping T, both wait for O.
    #[test]
    fn a_leave_held_only_by_leaving_nodes_is_not_held_elsewhere() {
        let w = world(PLAIN, A, false, N1, vec![(N1, N2)]);
        assert_eq!(kinds(&w, "leave-any-source"), ["lost"]);
        assert!(kinds(&w, "leave").is_empty());
    }

    /// N1 makes A leave T and syncs with B (keeping T, no rotator) first: held elsewhere, out by
    /// that bar, N1 drops T; B shares T with N2 no more, so N2 (its sibling, leaving by the same
    /// commit) never learns.
    #[test]
    fn a_sibling_leaving_by_the_same_commit_is_told_before_the_drop() {
        let w = world(Grants { b_t: Read, o: false, ..PLAIN }, A, false, N1, vec![(N1, B)]);
        assert_eq!(kinds(&w, "leave-held-bar"), ["told"]);
        assert!(kinds(&w, "leave").is_empty());
    }

    /// N1 alone holds T, through A (no O, N2 outside A): no peer will ever hold the leave.
    #[test]
    fn a_lone_leave_is_out_at_once() {
        let w = world(Grants { n2_a: Gone, o: false, ..PLAIN }, A, false, N1, vec![]);
        assert_eq!(kinds(&w, "leave-no-idle"), ["told"]);
        assert!(kinds(&w, "leave").is_empty());
    }

    /// Bound at once, N1 (no writer of T) finds every epoch of T blocked by its own departure,
    /// or none current where T is minted with A: it cannot log the leave.
    #[test]
    fn a_remover_that_may_not_rotate_logs_its_leave_unbound() {
        for derived in [false, true] {
            let w = world(Grants { a_t: Admin, ..PLAIN }, A, derived, N1, vec![(N1, N2), (N1, O)]);
            assert!(kinds(&w, "leave-no-wait").contains(&"log".to_string()));
            assert!(kinds(&w, "leave").is_empty());
        }
    }

    /// T is minted with A; A leaves T (its record grant). Bound once held elsewhere, N1 (having
    /// told O) has no current epoch of T to open its unit by and tell N2, and waits for N2
    /// forever.
    #[test]
    fn derived_epochs_stay_current_for_the_remover_until_out() {
        let g = Grants { a_t: Admin, ..PLAIN };
        assert_eq!(kinds(&world(g, A, true, N1, vec![(N1, O)]), "leave-two-bars"), ["told"]);
        assert!(kinds(&world(g, A, true, N1, vec![(N1, O)]), "leave").is_empty());
    }

    /// Every 101st family world (`-- 1 leave-exh` runs them all), and 20,000 random ones.
    #[test]
    #[ignore = "property"]
    fn leave_family_holds_plain() {
        let run = |r: LeaveRules| -> (LeaveStats, LeaveStats) {
            let fam = crate::family_on_every_core(LEAVE_FAMILY, 101, |k, st: &mut LeaveStats| leave_check(&leave_family(k), r, st));
            let rnd = crate::each_world(0x1ea7e, 0..20_000, |rng, st: &mut LeaveStats| leave_check(&random_leave_world(rng), r, st));
            (fam, rnd)
        };
        for st in <[LeaveStats; 2]>::from(run(LeaveRules::spec())) {
            assert!(st.worlds > 0 && st.failures == 0, "{:?}", st.fail.iter().map(|f| &f.0).collect::<Vec<_>>());
        }
        for (mode, kind) in [("leave-rotating", "content"), ("leave-any-source", "lost"), ("leave-held-bar", "told"), ("leave-no-idle", "told"), ("leave-two-bars", "told"), ("leave-no-wait", "log")] {
            let (fam, rnd) = run(LeaveRules::named(mode).unwrap());
            assert!(fam.kinds.contains_key(kind) && rnd.kinds.contains_key(kind), "{mode}: {:?} {:?}", fam.kinds, rnd.kinds);
        }
    }
}
