//! Two real engines over `session`, `opens` and `streams`, stepped by hand.

use osis_base::{Clock, ManualClock, Role, Strong, Tid, Time, Value};
use osis_crypto::SeededRng;
use osis_engine::sync::{Holding, Unit};
use osis_engine::{Config, Engine, Mutation};
use osis_schema::{Aspect, StaticSchema};
use osis_store::{MemoryBackend, MemoryRoot};
use osis_sync::opens::{Moved, Opens, holds::Fx};
use osis_sync::session::{Incoming, Session, Sessions, To};
use osis_sync::store::{Follow, Store};
use osis_sync::streams::Streams;
use osis_sync::types::{Cx, Entry, Out, Policy};
use osis_sync::{ConnId, NodeKey};
use std::collections::BTreeSet;
use std::sync::Arc;

static TEST: StaticSchema = StaticSchema::new("test.joint", "revision 1; aspect t:reg.0: string;");
const REG: Aspect<Value> = Aspect::new("t:reg.0", &TEST);

struct N {
    engine: Engine,
    store: Store,
    rng: SeededRng,
    clock: Arc<ManualClock>,
    follow: Follow,
    opens: Opens,
    fx: Fx,
    streams: Streams,
    sessions: Sessions,
    reported: Vec<osis_sync::opens::Reported>,
    policy: Policy,
    wanted: BTreeSet<Unit>,
    acts: Vec<&'static str>,
}

macro_rules! cx {
    ($n:expr, $out:expr) => {
        Cx { engine: &mut $n.engine, store: &mut $n.store, now: $n.clock.now_wall_ms(), mono: $n.clock.mono(), rng: &mut $n.rng, out: $out, policy: &$n.policy }
    };
}

impl N {
    fn new(seed: u64) -> N {
        let clock = Arc::new(ManualClock::new(Time(1_700_000_000_000)));
        let store = Store::open(Box::new(MemoryBackend::new()), Box::new(MemoryRoot::new()), Box::new(SeededRng::from_u64(seed ^ 1))).unwrap();
        let c: Arc<dyn Clock> = clock.clone();
        let engine = Engine::create(Box::new(MemoryBackend::new()), Box::new(MemoryRoot::new()), store.cipher(), Config::default(), c, Box::new(SeededRng::from_u64(seed))).unwrap();
        let streams = Streams::new(store.clone());
        N { engine, store, rng: SeededRng::from_u64(seed ^ 2), clock, follow: Follow::default(), opens: Opens::default(), fx: Fx::default(), streams, sessions: Sessions::default(), reported: Vec::new(), policy: Policy::default(), wanted: BTreeSet::new(), acts: Vec::new() }
    }

    fn leave(&mut self) -> bool {
        let mut f = None;
        let mut now: std::collections::BTreeMap<Unit, Holding> = self.engine.sync_held_added(&mut f).unwrap().into_iter().filter_map(|u| Some((u, self.engine.sync_held(&u).unwrap()?))).collect();
        for u in &self.wanted {
            now.entry(*u).or_insert(Holding::Wanted);
        }
        let was = self.store.syncs();
        let mut moved: Vec<(Unit, Option<Holding>)> = now.iter().filter(|(u, h)| was.get(u) != Some(h)).map(|(u, h)| (*u, Some(*h))).collect();
        moved.extend(was.keys().filter(|u| !now.contains_key(u)).map(|u| (*u, None)));
        self.store.set_holdings(&moved).unwrap();
        !moved.is_empty()
    }

    fn log(&mut self) -> bool {
        let mut acted = false;
        for (u, h) in self.store.syncs() {
            if !matches!(h, Holding::Read | Holding::Log) {
                continue;
            }
            let held: Vec<Entry> = self.store.entries(&u).unwrap();
            let mut add = Vec::new();
            for c in self.engine.commit_ids() {
                for e in self.engine.unit_entries(&u, &c).unwrap() {
                    if !held.iter().any(|x| self.engine.holds_entry(&e, &x.blob)) {
                        add.extend(self.engine.seal_entry(&u, &e, &[], &mut self.rng).unwrap());
                    }
                }
            }
            let (open, sealed) = self.engine.unit_records(&u).unwrap();
            for (rs, o) in [(open, true), (sealed, false)] {
                let want: BTreeSet<Tid> = rs.iter().map(|r| r.tid()).collect();
                if !rs.is_empty() && !held.iter().any(|x| self.engine.record_blob(&x.blob).is_some_and(|b| b.is_superset(&want))) {
                    add.extend(self.engine.seal_records(&u, &rs, o, &mut self.rng).unwrap());
                }
            }
            for m in add {
                let stamp = self.engine.signer_of(&u.tid).map(|w| osis_blob::Stamp::sign(&w.key, w.by, &u.name(), &m.id, &m.wrap));
                let code = self.store.log(&u, Entry { blob: m.id, wrap: m.wrap, stamp, own: true, class: osis_blob::Class::Durable, expires: None }, Some(m.bytes)).unwrap();
                assert_eq!(code, osis_proto::Code::OK);
                acted = true;
            }
        }
        acted
    }

    fn moved(&mut self, moved: Vec<Moved>) {
        let mut out = Vec::new();
        for m in moved {
            if let Moved::Joined(_, u) | Moved::Left(_, u, _) = &m {
                let on = self.opens.sources_of(u).into_iter().any(|s| self.opens.member_at(s, u).is_some_and(|m| m.own == osis_sync::types::SourceClass::Wanted));
                if on { self.wanted.insert(*u) } else { self.wanted.remove(u) };
                self.leave();
            }
            self.streams.moved(&mut cx!(self, &mut out), &mut self.sessions, &self.opens, m, &mut self.reported);
        }
        self.opens.on_reported(&mut self.reported);
    }

    fn settle(&mut self) {
        for round in 0.. {
            assert!(round < 60, "never at rest");
            let mut out = Vec::new();
            let mut moved = Vec::new();
            self.opens.start(&self.store).unwrap();
            let mut acted = false;
            for (t, on) in self.opens.founding() {
                self.engine.set_kept_at_readers(t, on).unwrap();
                acted = true;
            }
            self.engine.follow().unwrap();
            acted |= self.leave();
            if acted { self.acts.push("leave"); }
            let now = self.clock.now_wall_ms();
            acted |= self.follow.settle(&mut self.engine, &mut self.store, now).unwrap();
            if acted { self.acts.push("follow"); }
            acted |= self.log();
            if acted { self.acts.push("log"); }
            acted |= self.opens.live(&mut cx!(self, &mut out), &mut self.sessions, &mut self.fx, |o, c| o.settle(c, &mut moved)).unwrap();
            if acted { self.acts.push("opens"); }
            self.moved(moved);
            acted |= self.streams.settle(&mut cx!(self, &mut out), &mut self.sessions, &self.opens, &mut self.reported).unwrap();
            if acted { self.acts.push("streams"); }
            self.opens.on_reported(&mut self.reported);
            while let Some(c) = self.opens.releasing().first().copied() {
                while let Some(m) = self.opens.released(c) {
                    self.route(c, m);
                }
                acted = true;
            }
            if round > 50 {
                eprintln!("round {round}: {:?}", self.acts);
            }
            self.acts.clear();
            if !acted {
                break;
            }
        }
        self.opens.flush(&mut self.store).unwrap();
        self.opens.unloaded();
    }

    fn take(&mut self, c: ConnId, m: Incoming) {
        if self.opens.holds_back(c, &m) {
            return self.opens.hold(&mut self.sessions, c, m);
        }
        self.route(c, m);
    }

    /// Hands `m` on; one opens held and released is not held again.
    fn route(&mut self, c: ConnId, m: Incoming) {
        let mut out = Vec::new();
        let mut moved = Vec::new();
        match m.to() {
            Some(To::Opens) => self.opens.live(&mut cx!(self, &mut out), &mut self.sessions, &mut self.fx, |o, x| o.message(x, c, m, &mut moved)),
            Some(To::Streams) => self.streams.on_message(&mut cx!(self, &mut out), &mut self.sessions, &self.opens, c, m, &mut self.reported),
            x => panic!("{x:?}: {m:?}"),
        }
        self.moved(moved);
    }

    fn bytes(&mut self, c: ConnId, b: &[u8]) {
        let mut out = Vec::new();
        let pass = self.engine.open_pass();
        self.engine.begin_batch();
        let ms = self.sessions.get_mut(c).unwrap().receive(b, &mut cx!(self, &mut out)).unwrap();
        for m in ms {
            self.take(c, m);
        }
        self.settle();
        self.engine.end_batch().unwrap();
        self.settle();
        self.engine.close_pass(pass).unwrap();
        self.settle();
    }

    fn up(&mut self, c: ConnId, dialer: bool) {
        let mut out = Vec::new();
        let s = Session::new(c, NodeKey([9; 32]), dialer, 0, NodeKey([7; 32]), &mut cx!(self, &mut out));
        self.sessions.insert(s);
    }

    fn sends(&mut self) -> Vec<(ConnId, Vec<u8>)> {
        let mut out = Vec::new();
        self.sessions.take_sends(&mut out);
        out.into_iter().map(|o| match o { Out::Send(c, b) => (c, b), o => panic!("{o:?}") }).collect()
    }

    fn reads(&mut self, t: &Tid) -> Option<Value> {
        self.engine.get(t, &REG.name()).unwrap()
    }
}

const D: ConnId = ConnId(1);
const A: ConnId = ConnId(ConnId::ACCEPTED | 1);

fn run(ns: &mut [N; 2]) {
    let mut sent = [0u64; 2];
    for round in 0.. {
        assert!(round < 400, "a storm");
        let mut any = false;
        for i in 0..2 {
            ns[i].settle();
            for (c, b) in ns[i].sends() {
                any = true;
                sent[i] += b.len() as u64;
                ns[i].sessions.taken(c, sent[i]);
                ns[1 - i].bytes(if i == 0 { A } else { D }, &b);
            }
        }
        if !any {
            return;
        }
    }
}

fn join(ns: &mut [N; 2]) {
    ns[0].up(D, true);
    ns[1].up(A, false);
    run(ns);
}

#[test]
fn two_engines_meet() {
    let mut ns = [N::new(10), N::new(20)];
    let [a, b] = &mut ns;
    // each knows the other's node thing
    let shown = |n: &mut N| {
        let t = n.engine.tid();
        let mut cs: Vec<_> = n.engine.commit_ids().into_iter().filter(|c| n.engine.header(c).unwrap().things().contains(&t)).collect();
        cs.sort_by_key(|c| n.engine.header(c).unwrap().ts);
        cs.into_iter().map(|c| n.engine.package(&c).unwrap().unwrap()).collect::<Vec<_>>()
    };
    let of_b = shown(b);
    let pass = a.engine.open_pass();
    for p in of_b {
        a.engine.take_package(&p).unwrap();
    }
    let (me, you) = (a.engine.tid(), b.engine.tid());
    let mut m = Mutation::new();
    let t = a.engine.new_thing(&mut m, me);
    m.set(t, &REG, &Value::Str("one".into())).unwrap();
    a.engine.commit(m).unwrap();
    a.engine.hold(Strong(t)).unwrap();
    a.engine.grant(&t, you, &osis_schema::core_types::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None, keys: None }).unwrap();
    a.engine.close_pass(pass).unwrap();
    b.engine.hold(Strong(t)).unwrap();
    join(&mut ns);
    assert_eq!(ns[1].reads(&t), Some(Value::Str("one".into())));
    let mut m = Mutation::new();
    m.set(t, &REG, &Value::Str("two".into())).unwrap();
    ns[1].clock.advance(1000);
    ns[1].engine.commit(m).unwrap();
    run(&mut ns);
    assert_eq!(ns[0].reads(&t), Some(Value::Str("two".into())));
}
