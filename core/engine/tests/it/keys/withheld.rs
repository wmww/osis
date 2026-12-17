//! What a node makes of role commits it is shown without all they say (spec/commits.md §2, §4 Undecided,
//! spec/keys.md §1 Frozen): by who signed them, and by a server that keeps parts back.

use super::*;

/// `pack` with the parts on `keep` alone.
fn showing(pack: &Package, keep: &[&str]) -> Package {
    let mut b = CommitBlob::decode(&pack.bytes).unwrap();
    let h = b.header.clone();
    b.parts.retain(|p| keep.contains(&h.aspects[p.ai].ak.as_str()));
    Package { bytes: b.encode(), ..pack.clone() }
}

impl World {
    /// Node `by` signs a role commit on `on`, which every other node gets `keep` of.
    pub(super) fn signs(&mut self, by: usize, on: &str, ends: &[&str], list: bool, grants: &[(&str, Option<Role>)], keep: &[&str]) -> Package {
        self.signs_with(by, on, ends, list, grants, keep, |_, _| ())
    }

    /// `signs`, its header marking the grants `head` leaves and opening what it says.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn signs_with(&mut self, by: usize, on: &str, ends: &[&str], list: bool, grants: &[(&str, Option<Role>)], keep: &[&str], head: impl FnOnce(&mut Vec<(Actor, [u8; 32])>, &mut Option<osis_commit::Opens>)) -> Package {
        let t = self.things[on];
        let ends: Vec<Actor> = ends.iter().map(|a| self.actor(a)).collect();
        let grants: Vec<_> = grants.iter().map(|(a, r)| (self.actor(a), r.map(grant))).collect();
        let c = self.nodes[by].engine.sign_role(&t, &ends, list, &grants, head).unwrap().unwrap();
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
        let mut pack = self.nodes[by].engine.package(&c).unwrap().unwrap();
        pack.bytes = self.nodes[by].engine.take_forged(&c).unwrap();
        let pack = showing(&pack, keep);
        for i in (0..self.nodes.len()).filter(|i| *i != by).collect::<Vec<_>>() {
            let _ = self.nodes[i].receive(&pack);
        }
        pack
    }

    /// Node `i` is served `pack` as it is, by a server that may hold parts of it back.
    pub(super) fn serves(&mut self, i: usize, pack: &Package) -> osis_engine::Result<osis_engine::Ingested> {
        self.nodes[i].receive(pack)
    }

    pub(super) fn role(&self, i: usize, on: &str, who: &str) -> Option<Role> {
        let (t, a) = (self.things[on], self.actor(who));
        [Admin, Write, Read, Sync].into_iter().find(|r| self.nodes[i].engine.some_reading_gives(&t, &a, *r))
    }
}

// spec/commits.md §2 (withheld.py J0, J1): whoever holds a role can sign a role commit and hand out its header
// alone, also after it was removed. It stops no writer and ends nobody, on the thing and on what reads it.
#[test]
fn a_header_alone_stops_nobody() {
    let every = ["#0", "#1", "#2", "#3"];
    for on in ["t", "M"] {
        for removed in [false, true] {
            for (ends, gives, list) in [(&[][..], Read, false), (&[], Admin, false), (&every, Admin, true), (&every, Read, false)] {
                let mut w = osis_base::copying::cached(&format!("a header alone, removed {removed}"), || {
                    let mut w = World::new(4);
                    w.make(&["M", "t"]);
                    w.given(&[("M", "#1", Read), ("M", "#2", Read), ("t", "M", Read), ("t", "#1", Read), ("t", "#3", Write)]);
                    if removed {
                        w.removes(0, "t", "#1");
                        w.removes(0, "M", "#1");
                        w.note();
                        [0, 2, 3].into_iter().for_each(|i| w.sync(i));
                    }
                    w
                }, World::copy);
                let case = format!("{on}, removed {removed}, {ends:?}");
                w.gone.insert(1);
                // its part ends them or gives itself admin: kept back
                let says: Vec<(&str, Option<Role>)> = if ends.is_empty() { vec![("#1", Some(gives))] } else { ends.iter().map(|a| (*a, None)).collect() };
                w.signs(1, on, ends, list, &says, &[]);
                w.removes(0, "M", "#2");
                let c = w.writes(3, "t", "one").expect(&case);
                w.tell();
                assert_eq!(w.hears(1, &c), !removed, "{case}");
                let c = w.writes(3, "t", "two").expect(&case);
                w.tell();
                assert!(!w.hears(2, &c) && w.hears(1, &c) != removed, "{case}");
                assert_eq!(w.reads(0, "t").as_deref(), Some("two"), "{case}");
            }
        }
    }
}

// spec/commits.md §2, §4: a part that does otherwise than its header says is bad input and the header's ends
// stand. So whoever got the part, and whoever got the header alone, read the same roster.
#[test]
fn a_part_that_does_otherwise_than_its_header() {
    let full = &["roles.0"][..];
    type Case = (&'static str, &'static [&'static str], Option<bool>, &'static [(&'static str, Option<Role>)], [Option<Role>; 2]);
    // whether its header marks a grant none is put of, or none of those put; #1's and #2's role after, both writers before
    let cases: [Case; 7] = [
        ("removes whom it does not name", &[], None, &[("#1", None)], [Some(Write), Some(Write)]),
        ("removes one besides", &["#2"], None, &[("#1", None), ("#2", None)], [Some(Write), None]),
        ("leaves out whom it names", &["#1", "#2"], None, &[("#1", None)], [None, None]),
        ("puts a grant it does not mark", &["#2"], Some(false), &[("#1", Some(Admin)), ("#2", None)], [Some(Write), None]),
        // no fault, but it does nothing
        ("lowers whom it does not name", &[], None, &[("#1", Some(Read))], [Some(Write), Some(Write)]),
        ("lowers one besides", &["#2"], None, &[("#1", Some(Read)), ("#2", None)], [Some(Write), None]),
        ("marks a grant it does not put", &["#2"], Some(true), &[("#2", None)], [Some(Write), None]),
    ];
    for (name, ends, marks, grants, want) in cases {
        let mut w = World::new(5);
        w.make(&["t"]);
        w.given(&[("t", "#1", Write), ("t", "#2", Write), ("t", "#3", Admin), ("t", "#4", Read)]);
        // one more hears of it by its header, then is offered the part
        let mut late = w.copy();
        let pack = w.signs_with(3, "t", ends, true, grants, full, |puts, _| match marks {
            Some(true) => puts.push((Actor::PUBLIC, [7; 32])),
            Some(false) => puts.clear(),
            None => {}
        });
        late.nodes[0].receive(&showing(&pack, &[])).unwrap();
        let got = |w: &World, i| ["#1", "#2"].map(|a| w.role(i, "t", a));
        assert_eq!(got(&late, 0), want, "{name}: by its header");
        let _ = late.nodes[0].receive(&pack);
        assert_eq!((got(&w, 0), got(&late, 0)), (want, want), "{name}");
    }
}

/// What W is shown of one role commit: nothing, its header and keys without what it grants, all of it.
const SHOWN: [Option<&[&str]>; 3] = [None, Some(&["keys.0", "secrets.0"]), Some(&["roles.0", "keys.0", "secrets.0"])];

/// The role commits of one story, made on `on` while W (#3) hears nothing. The last ends #2.
type Story = (&'static str, fn(&mut World, &'static str));

const STORIES: [Story; 5] = [
    ("removed", |w, on| w.removes(0, on, "#2")),
    ("by one made admin", |w, on| {
        w.grants(0, on, "#1", Admin);
        w.removes(1, on, "#2");
    }),
    ("by one raised to admin", |w, on| {
        w.grants(0, on, "#1", Read);
        w.grants(0, on, "#1", Admin);
        w.removes(1, on, "#2");
    }),
    ("by one lowered since", |w, on| {
        w.grants(0, on, "#1", Admin);
        w.lowers(0, on, "#1", Write);
        w.tell();
        w.times(0, on, "#2");
        w.tell();
        w.finalizes(1, on);
    }),
    ("by a writer, its grant timed", |w, on| {
        w.grants(0, on, "#1", Write);
        w.times(0, on, "#2");
        w.tell();
        w.finalizes(1, on);
    }),
];

impl World {
    pub(super) fn lowers(&mut self, by: usize, on: &str, who: &str, role: Role) {
        let (t, a) = (self.things[on], self.actor(who));
        self.nodes[by].engine.lower(&t, &Lowering { actor: a, new: Some(grant(role)), retain: None }).unwrap();
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
    }

    /// `who`'s read ends by the clock, which passes it.
    pub(super) fn times(&mut self, by: usize, on: &str, who: &str) {
        let (t, a) = (self.things[on], self.actor(who));
        let until = osis_base::Clock::now_wall_ms(&*self.nodes[by].clock).0 + 60_000;
        self.nodes[by].engine.lower(&t, &Lowering { actor: a, new: Some(ct::Grant { until: Some(osis_base::Time(until)), ..grant(Read) }), retain: None }).unwrap();
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
    }

    /// The time of every grant passes, and node `by` alone acts on it.
    pub(super) fn finalizes(&mut self, by: usize, on: &str) {
        self.nodes.iter().for_each(|p| p.clock.advance(120_000));
        let pass = self.nodes[by].engine.open_pass();
        self.nodes[by].engine.close_pass(pass).unwrap();
        if on == "t" {
            self.writes(by, on, "after").unwrap();
        }
        assert_eq!(self.role(by, on, "#2"), None);
    }
}

impl World {
    /// This world as it stands, to go another way.
    fn twin(&mut self) -> World {
        let nodes = osis_base::copying::copying(|| self.nodes.iter_mut().map(|p| p.copy().unwrap()).collect());
        self.with(nodes)
    }

    /// The same, its nodes but `i` as they first were.
    fn alone(&mut self, i: usize) -> World {
        let at = self.nodes[i].copy().unwrap();
        let mut nodes: Vec<Peer> = (0..self.nodes.len()).map(|_| Peer::new(0, T0).unwrap()).collect();
        nodes[i] = at;
        self.with(nodes)
    }

    fn with(&self, nodes: Vec<Peer>) -> World {
        World { nodes, made: self.made.clone(), sealed: BTreeMap::new(), rng: osis_crypto::SeededRng::from_u64(8), ears: self.ears.clone(), things: self.things.clone(), gone: self.gone.clone(), rests: self.rests }
    }
}

// spec/commits.md §4 Undecided, spec/keys.md §1 Frozen (withheld.py's stories): a server that is W's only peer keeps back
// what it likes. W is never stopped from writing, and never hands the removed party the key made without it: no
// box there, and no history that holds it. Once W hears the rest, all is as if it always had.
//
// Each story on the thing W writes, and on the actor it is read by, whose log W follows.
macro_rules! keeps_back {
    ($($test:ident: $story:literal,)*) => {
        $(mod $test {
            #[test]
            fn parts_of_a_thing() {
                super::kept_back("t", $story);
            }

            #[test]
            fn parts_of_a_log() {
                super::kept_back("M", $story);
            }
        })*
    };
}

keeps_back! {
    removed: "removed",
    by_one_made_admin: "by one made admin",
    by_one_raised_to_admin: "by one raised to admin",
    by_one_lowered_since: "by one lowered since",
    by_a_writer_its_grant_timed: "by a writer, its grant timed",
}

fn kept_back(on: &'static str, story: &str) {
    let mut base = osis_base::copying::cached(&format!("kept back on {on}"), || {
        let mut base = World::new(5);
        // by "u", W knows who #1 is
        base.make(&["M", "t", "u"]);
        for (on, to, role) in [("u", "#1", Read), ("u", "#3", Write), ("M", "#4", Read), ("t", "M", Read), ("t", "#4", Read), ("t", "#3", Write), (on, "#2", Read)] {
            base.grants(0, on, to, role);
        }
        base
    }, World::copy);
    let (name, story) = STORIES.into_iter().find(|x| x.0 == story).unwrap();
    {
        let mut w = base.twin();
        let before = w.made.len();
        w.gone.insert(3);
        let mut hostile_one = w.nodes[4].copy().unwrap();
        story(&mut w, on);
        w.tell();
        let hidden = w.writes(0, "t", "hidden").unwrap();
        w.tell();
        assert!(!w.hears(2, &hidden), "{on}, {name}");
        // what the story made on the thing is kept back at will; all else comes whole or not at all
        let t = w.things[on];
        let header = |p: &Package| CommitBlob::decode(&p.bytes).unwrap().header;
        let (mine, rest): (Vec<_>, Vec<_>) = w.made[before..].iter().cloned().partition(|p| header(p).role.is_some() && header(p).aspects[0].tid == t);
        // a reader signs that it ends those who act: ordered after what let them, before what they did
        let junk = {
            let h = &mut hostile_one;
            let at = header(&mine[0]).ts;
            h.clock.set(osis_base::Time(at.wall_ms().0 + 1));
            let ends = ["#0", "#1"].map(|a| w.actor(a));
            let c = h.engine.sign_role(&t, &ends, true, &ends.map(|a| (a, None)), |_, _| ()).unwrap().unwrap();
            let junk = showing(&h.engine.package(&c).unwrap().unwrap(), &[]);
            assert!(header(&junk).ts > at && mine.get(1).is_none_or(|p| header(&junk).ts < header(p).ts));
            junk
        };
        // each whole or without what it grants; or one of them not at all, the rest whole
        let n = mine.len();
        let mut hows: Vec<Vec<usize>> = (0..1usize << n).map(|x| (0..n).map(|i| 1 + (x >> i & 1)).collect()).collect();
        hows.extend((0..n).map(|gone| (0..n).map(|i| if i == gone { 0 } else { 2 }).collect()));
        let mut alone = w.alone(3);
        // junk and content together or neither; each alone where all is held back
        let each = |b: usize, h: &Vec<usize>| b == 0 || b == 3 || h.iter().all(|x| *x == 1);
        for (ways, how) in (0..4).flat_map(|b| hows.iter().map(move |h| (b, h))).filter(|(b, h)| each(*b, h)) {
            let (hostile, content) = (ways & 1 == 1, ways & 2 == 2);
            let case = format!("{on}, {name}: {how:?}, junk {hostile}, content {content}");
            // the others are needed only where W then hears them
            let converges = name == "by one raised to admin" && ways == 3 && how.iter().all(|h| *h == 1);
            alone.nodes[3] = w.nodes[3].copy().unwrap();
            (alone.made, alone.ears) = (w.made.clone(), w.ears.clone());
            let mut twin = converges.then(|| w.twin());
            let w = twin.as_mut().unwrap_or(&mut alone);
            w.gone.clear();
            let pass = w.nodes[3].engine.open_pass();
            // before the key it names: one that fails goes as spent unless a section names it
            if content {
                for p in &rest {
                    w.serves(3, p).unwrap();
                }
            }
            for (i, p) in mine.iter().enumerate() {
                if let Some(keep) = SHOWN[how[i]] {
                    // a log shows no secrets
                    let keep: Vec<&str> = keep.iter().copied().filter(|ak| on == "t" || *ak != "secrets.0").collect();
                    w.serves(3, &showing(p, &keep)).unwrap();
                }
                if hostile && i == 0 {
                    w.serves(3, &junk).unwrap();
                }
            }
            if how.iter().all(|h| *h == 2) {
                assert!(mine.iter().all(|p| w.nodes[3].engine.holds_commit(&p.id)), "{case}");
            }
            w.nodes[3].engine.close_pass(pass).unwrap();
            w.nodes[3].engine.passes_in_flight(&BTreeSet::new()).unwrap();
            w.writes(3, "t", "mine").expect(&case);
            w.note();
            assert!(!w.hears(2, &hidden), "{case}: W hands on the key made without it");
            if converges {
                w.tell();
                let last = w.writes(3, "t", "last").expect(&case);
                w.tell();
                assert!(!w.hears(2, &last) && w.hears(4, &last), "{case}: told the rest");
                assert_eq!([0, 3, 4].map(|i| w.reads(i, "t")), [(); 3].map(|()| Some("last".into())), "{case}");
            }
        }
    }
}

// spec/keys.md §1 Frozen: a removal made through an actor whose log W is not shown, as its header alone, is not
// judged: the next key rests on it, and W hands that on no more than the removal's own.
#[test]
fn a_key_resting_on_what_cannot_be_judged() {
    let mut w = World::new(5);
    w.make(&["N", "t", "u"]);
    w.given(&[("u", "#1", Read), ("u", "#3", Write), ("t", "#2", Read), ("t", "#4", Read), ("t", "#3", Write), ("t", "N", Admin)]);
    let before = w.made.len();
    w.gone.insert(3);
    w.grants(0, "N", "#1", Admin);
    w.removes(1, "t", "#2");
    w.tell();
    let (t, all) = (w.things["t"], ["#0", "#3", "#4", "N"].map(|a| w.actor(a)));
    w.nodes[0].engine.rotate_boxing_only(&t, &all).unwrap();
    let hidden = w.writes(0, "t", "hidden").unwrap();
    w.tell();
    let header = |p: &Package| CommitBlob::decode(&p.bytes).unwrap().header;
    let mine: Vec<Package> = w.made[before..].iter().filter(|p| header(p).aspects[0].tid == t).cloned().collect();
    let pass = w.nodes[3].engine.open_pass();
    for p in mine.iter().filter(|p| p.id == hidden).chain(mine.iter().filter(|p| p.id != hidden)) {
        let bare = header(p).author == w.node(1);
        w.serves(3, &if bare { showing(p, &[]) } else { p.clone() }).unwrap();
    }
    w.nodes[3].engine.close_pass(pass).unwrap();
    w.writes(3, "t", "mine").unwrap();
    w.gone.clear();
    w.note();
    assert!(!w.hears(2, &hidden));
    w.tell();
    let last = w.writes(3, "t", "last").unwrap();
    w.tell();
    assert!(!w.hears(2, &last) && w.hears(4, &last));
}

// spec/keys.md §9: a frozen key is kept, so it counts as soon as it can be judged.
#[test]
fn a_frozen_key_is_kept() {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.given(&[("t", "#1", Read), ("t", "#2", Read), ("t", "#3", Write)]);
    let before = w.made.len();
    w.gone.insert(3);
    w.grants(0, "t", "#1", Admin);
    w.removes(1, "t", "#2");
    w.tell();
    let key = w.current("t");
    let [raises, removes] = &w.made[before..] else { panic!("two role commits") };
    let (raises, removes) = (raises.clone(), removes.clone());
    for p in [showing(&raises, &[]), removes] {
        let pass = w.nodes[3].engine.open_pass();
        w.serves(3, &p).unwrap();
        w.nodes[3].engine.close_pass(pass).unwrap();
    }
    let under = |w: &mut World, v| {
        let c = w.writes(3, "t", v).unwrap();
        w.nodes[3].engine.package(&c).unwrap().unwrap().under.into_iter().map(|x| x.2).collect::<Vec<_>>()
    };
    assert_ne!(under(&mut w, "meanwhile"), [key]);
    w.serves(3, &raises).unwrap();
    assert_eq!(under(&mut w, "after"), [key]);
}

// spec/commits.md §4 Undecided: what fails here for a part W lacks is not judged invalid, so W keeps it: what
// one lowered in it wrote after, or before and unheard by who lowered it. A reader who says it raised somebody
// makes nothing so: what a removed writer wrote goes.
#[test]
fn what_is_kept_until_it_can_be_judged() {
    for case in ["after", "before", "removed"] {
        let mut w = World::new(5);
        w.make(&["t"]);
        w.given(&[("t", "#1", Admin), ("t", "#2", Read), ("t", "#3", Write)]);
        w.gone.insert(3);
        let writes = |w: &mut World| w.writes(1, "t", "later").unwrap();
        let before = (case == "before").then(|| writes(&mut w));
        match case {
            "removed" => {
                w.signs(2, "t", &[], true, &[("#1", Some(Admin))], &[]);
                w.removes(0, "t", "#1");
            }
            _ => w.lowers(0, "t", "#1", Write),
        }
        let role = w.nodes[0].engine.commit_ids().into_iter().filter(|c| w.nodes[0].engine.header(c).unwrap().role.as_ref().is_some_and(|r| r.is_end())).collect::<Vec<_>>();
        let [lowers] = role[..] else { panic!("{case}: one end") };
        let lowers = w.nodes[0].engine.package(&lowers).unwrap().unwrap();
        if case == "after" {
            w.serves(1, &lowers).unwrap();
        }
        let c = before.unwrap_or_else(|| writes(&mut w));
        let content = w.nodes[1].engine.package(&c).unwrap().unwrap();
        let shown = if case == "removed" { lowers.clone() } else { showing(&lowers, &[]) };
        w.serves(3, &shown).unwrap();
        let _ = w.serves(3, &content);
        w.nodes[3].engine.passes_in_flight(&BTreeSet::new()).unwrap();
        assert_ne!(w.reads(3, "t").as_deref(), Some("later"), "{case}: it applies nothing meanwhile");
        let held = w.nodes[3].engine.package(&c).unwrap().is_some_and(|p| !CommitBlob::decode(&p.bytes).unwrap().parts.is_empty());
        assert_eq!(held, case != "removed", "{case}");
        if held {
            w.serves(3, &lowers).unwrap();
            assert_eq!(w.reads(3, "t").as_deref(), Some("later"), "{case}");
        }
    }
}

// spec/keys.md §1: what `keys.0` says a box is sealed to is its writer's word. One of `t`'s writers boxes every
// reader but `M`'s, for which it puts junk: whoever reads `M` too finds it false and adds the box, with no rotation.
#[test]
fn a_false_box_is_added_again() {
    let mut w = World::new(4);
    w.make(&["M", "t"]);
    w.given(&[("M", "#2", Read), ("M", "#3", Read), ("t", "M", Read), ("t", "#1", Write), ("t", "#3", Write)]);
    let (t, m, of_m) = (w.things["t"], w.actor("M"), w.current("M"));
    let boxed = ["#0", "#1", "#3"].map(|a| w.actor(a));
    w.nodes[1].engine.open_pass();
    w.nodes[1].engine.rotate_boxing_only(&t, &boxed).unwrap();
    w.note();
    let k = w.current("t");
    let mut f = Forged::default();
    let secret = osis_keys::BoxSecret::of(&w.nodes[1].engine.grant_secrets(&t, &m)[0]);
    let at = secret.name(&k, &m);
    f.keys.sealed_to.insert(at, [secret.key(&k, &of_m)].into());
    f.secrets.boxes.insert(at, Value::Bytes(vec![7; 1200]));
    w.forges(1, "t", f);
    w.note();
    w.leaves(1);
    w.tell();
    w.writes(3, "t", "two").unwrap();
    w.tell();
    assert_eq!(w.reads(2, "t").as_deref(), Some("two"));
    assert_eq!(w.current("t"), k, "no rotation");
}
