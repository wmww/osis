//! A model's world as osis-perm takes it, and what the two say of it.

use osis_base::{ActorId, ActingKeyId, CommitId, Role, SuccessionId, Tid, Ts};
use osis_perm::{Commit, CommitList, Content, Delta, DeltaClass, Gives, Grant, GrantWrite, Keys, Moves, Part, PartKind, Perm, Side, Succession, Verdict, Word, WriteId};
use roles_model::model::{self as m, Id, Kind, Model, Piece, View, World};
use std::collections::{BTreeMap, BTreeSet};

pub fn tid(a: m::Tid) -> Tid {
    let mut b = [0; 24];
    b[..4].copy_from_slice(&a.to_be_bytes());
    Tid::from_bytes(b)
}

pub fn act(a: m::Tid) -> ActorId {
    if a == m::PUBLIC {
        return ActorId::PUBLIC;
    }
    // (above the public's: writes of one ms are ordered by these, and the model has the public first)
    let mut b = [0xff; 32];
    b[4..8].copy_from_slice(&a.to_be_bytes());
    ActorId::from_bytes(b)
}

pub fn sid(c: Id) -> SuccessionId {
    SuccessionId(cid(c).0)
}

/// A set of `f`'s keys, by name.
pub fn set(f: m::Tid, s: Id) -> SuccessionId {
    if s == m::FIRST { SuccessionId::first(&act(f)) } else { sid(s) }
}

pub fn cid(c: Id) -> CommitId {
    let mut b = [0; 32];
    b[..8].copy_from_slice(&(c as u64 + 1).to_be_bytes());
    CommitId(b)
}

pub fn uncid(c: &CommitId) -> Id {
    u64::from_be_bytes(c.0[..8].try_into().unwrap()) as usize - 1
}

pub fn key(k: m::KeyId) -> ActingKeyId {
    let mut b = [0; 32];
    b[..4].copy_from_slice(&k.to_be_bytes());
    ActingKeyId(b)
}

pub fn keys(k: &m::Keys) -> Keys {
    Keys { admin: k.0.map(key), write: key(k.1), read: key(k.2) }
}

pub fn ms(t: u64) -> Ts {
    Ts::make(osis_base::Time(t), 0).unwrap()
}

pub fn role(r: roles_model::Role) -> Option<Role> {
    match r {
        roles_model::Role::None => None,
        roles_model::Role::Sync => Some(Role::Sync),
        roles_model::Role::Read => Some(Role::Read),
        roles_model::Role::Write => Some(Role::Write),
        roles_model::Role::Admin => Some(Role::Admin),
    }
}

pub fn list<'a>(s: impl IntoIterator<Item = &'a Id>) -> CommitList {
    CommitList::new(s.into_iter().map(|&c| cid(c)))
}

/// Commit `c` of `w`, received at `at`.
pub fn commit(w: &World, c: Id, at: u64) -> Result<Commit, Succession> {
    let x = &w.commits[c];
    let signed: Vec<ActingKeyId> = x.keys.iter().map(|&k| key(k)).collect();
    match &x.kind {
        Kind::Next(k, names) => Err(Succession { id: sid(c), actor: act(x.author), ts: ms(x.ts), received: at, signed, gives: w.to.get(&c).map(|&t| Gives::To(set(x.author, t))).or(k.as_ref().map(|k| Gives::Keys(keys(k)))).unwrap_or(Gives::Nothing), names: names.iter().map(|&s| set(x.author, s)).collect(), puts_out: w.puts.get(&c).into_iter().flatten().map(|&s| set(x.author, s)).collect(), inner_author: None }),
        Kind::On { on, parts, names, against } => {
            let of = |p: &Piece| {
                let kind = match p {
                    Piece::Grant { actor, role: r, flag, list: l } => PartKind::Grant(GrantWrite { actor: act(*actor), value: role(*r).map(|role| Grant { role, may_grant: *flag, floor: None }), list: l.as_ref().map(list) }),
                    Piece::Content { needs } => PartKind::Delta(delta(role(*needs).unwrap(), DeltaClass::Plain)),
                    Piece::Purge => PartKind::Delta(delta(Role::Write, DeltaClass::Purge { destroy: false })),
                };
                Part { on: tid(*on), kind }
            };
            let word = (!against.is_empty()).then(|| Word { on: tid(*on), names: list(names), against: against.iter().map(|&a| cid(a)).collect() });
            Ok(Commit { id: cid(c), ts: ms(x.ts), received: at, author: act(x.author), signed, word, parts: parts.iter().map(of).collect() })
        }
    }
}

pub fn delta(needs: Role, class: DeltaClass) -> Delta {
    Delta { aspect: osis_base::Ak::new("doc.0").unwrap(), needs, class }
}

/// A node that holds the records of `w`.
pub fn start(w: &World) -> Perm {
    let mut p = Perm::default();
    let actors: Vec<(ActorId, Option<Keys>)> = w.actors.iter().map(|(a, k)| (act(*a), Some(keys(k)))).collect();
    let records: Vec<(Tid, Option<ActorId>)> = w.things.iter().map(|(t, a)| (tid(*t), Some(act(*a)))).collect();
    p.sync(&Moves { records: &records, actors: &actors, ..Moves::default() }, &BTreeMap::new());
    p
}

/// `came` of `w`, each with when it came, and `gone`.
pub fn give(p: &mut Perm, w: &World, came: &[(Id, u64)], gone: &[Id]) -> osis_perm::Changed {
    let (mut commits, mut successions) = (vec![], vec![]);
    for &(c, at) in came {
        match commit(w, c, at) {
            Ok(c) => commits.push(c),
            Err(s) => successions.push(s),
        }
    }
    let (gone, gone_successions): (Vec<CommitId>, Vec<SuccessionId>) = gone.iter().map(|&c| (cid(c), sid(c))).unzip();
    p.sync(&Moves { gone: &gone, gone_successions: &gone_successions, commits: &commits, successions: &successions, ..Moves::default() }, &BTreeMap::new())
}

pub fn part(x: &WriteId) -> (Id, usize) {
    (uncid(&x.0), x.1 as usize)
}

fn verdicts(p: &Perm, open: bool) -> m::Verdicts {
    let of = |v: Option<Verdict>| v.map(|v| (v == Verdict::Stands, v == Verdict::Open));
    p.verdicts(open).iter().map(|(id, v)| (part(id), v.map(of))).collect()
}

/// `part`, or what a succession takes by its date as the model names that.
pub fn place(p: &Perm, x: &WriteId) -> (Id, usize) {
    let roles = [roles_model::Role::Sync, roles_model::Role::Read, roles_model::Role::Write, roles_model::Role::Admin];
    match p.dated(x) {
        Some((s, t)) => {
            if x.1 == 32 {
                return (uncid(&s.into()), 94 + 100 * (1 + u32::from_be_bytes(t.as_bytes()[..4].try_into().unwrap()) as usize));
            }
            (uncid(&s.into()), m::hiding(u32::from_be_bytes(t.as_bytes()[..4].try_into().unwrap()), if x.1 < 8 { m::Need::Role(roles[x.1 as usize % 8]) } else { m::Need::Flag(roles[x.1 as usize % 8]) }))
        }
        // (what a self-revoke takes of its author's own)
        None if x.1 >> 30 == 1 => (uncid(&x.0), 80 + (x.1 & 0xff) as usize),
        None => part(x),
    }
}

pub fn trust(p: &Perm) -> BTreeSet<(Id, usize)> {
    p.trust().iter().map(|x| place(p, x)).collect()
}

/// Where `p` reads otherwise than the model does `v`.
pub fn compare(w: &World, v: &View, p: &Perm) -> Option<String> {
    let model = Model::new(w, v);
    for open in [true, false] {
        let a = model.verdicts(open);
        let b = verdicts(p, open);
        if a != b {
            let d: Vec<_> = a.keys().chain(b.keys()).collect::<BTreeSet<_>>().into_iter().filter(|k| a.get(k) != b.get(k)).map(|k| (k, a.get(k), b.get(k))).collect();
            return Some(format!("open {open}: (part, the model, perm) {d:?}"));
        }
    }
    // (what a pending thing holds is read by nobody)
    let undecided = model.undecided();
    for ((c, k), (roles, mine)) in model.contents().into_iter().filter(|x| !undecided.contains(&w.on(x.0.0).unwrap())) {
        let id = WriteId(cid(c), k as u32);
        let has = |r| roles.contains(&r);
        let ok = match &w.parts(c)[k] {
            Piece::Purge => p.request_roles(&id).map(|r| (r.admin, r.write)) == Some((has(roles_model::Role::Admin), has(roles_model::Role::Write))),
            Piece::Content { needs } => p.content(&id) == Some(if has(*needs) { Content::Valid } else if !mine { Content::Hidden } else { Content::Invalid }),
            Piece::Grant { .. } => true,
        };
        if !ok {
            return Some(format!("content ({c}, {k}): the model {roles:?}, its author's {mine}; perm {:?} {:?}", p.content(&id), p.request_roles(&id)));
        }
    }
    if p.undecided() != undecided.iter().map(|&t| tid(t)).collect() {
        return Some(format!("undecided: the model {undecided:?}, perm {:?}", p.undecided()));
    }
    let listed = p.forks();
    if listed.open != p.open_forks() {
        return Some(format!("open forks: listed {:?}, told of {:?}", listed.open, p.open_forks()));
    }
    let forks: BTreeSet<BTreeSet<(Id, usize)>> = listed.open.iter().map(|f| f.iter().map(|x| place(p, x)).collect()).collect();
    // (what a self-revoke takes of its author's own is told as the self-revoke)
    let theirs: BTreeSet<BTreeSet<(Id, usize)>> = model.forks().into_iter().map(|f| f.into_iter().map(|x| if (40..90).contains(&x.1) { (x.0, x.1 % 10) } else { x }).collect()).collect();
    if forks != theirs {
        return Some(format!("forks: the model {:?}, perm {forks:?}", model.forks()));
    }
    let keys: BTreeSet<m::Set> = listed.keys.iter().map(|f| f.rivals.iter().map(|s| uncid(&(*s).into())).collect()).collect();
    if keys != model.key_forks() {
        return Some(format!("forks of keys: the model {:?}, perm {keys:?}", model.key_forks()));
    }
    let hidden: m::Set = p.hidden().iter().map(uncid).collect();
    if hidden != model.hidden() {
        return Some(format!("hidden: the model {:?}, perm {hidden:?}", model.hidden()));
    }
    let matters: BTreeSet<Tid> = p.matters().into_keys().collect();
    let theirs: BTreeSet<Tid> = model.matters().into_iter().map(tid).collect();
    if matters != theirs {
        return Some(format!("matters: the model {theirs:?}, perm {matters:?}"));
    }
    let gs: Vec<m::Grant> = w.things.keys().flat_map(|&t| w.actors.keys().map(move |&a| (a, t))).collect();
    let sides = model.sides(&gs);
    for ((g, r), x) in sides {
        let of = |side| p.gives(&act(g.0), &tid(g.1), role(r).unwrap(), None, side);
        let y = (of(Side::Surely), of(Side::May));
        if x != y {
            return Some(format!("{g:?} gives {r:?} on every side, on some: the model {x:?}, perm {y:?}"));
        }
    }
    for (((c, k), r), x) in model.content_sides().into_iter().filter(|x| matches!(w.parts(x.0.0.0)[x.0.0.1], Piece::Content { .. })) {
        let it = commit(w, c, v.held[&c]).unwrap();
        let of = |side| p.judge_as(&it, k as u32, side) == Some(Content::Valid);
        let y = (of(Side::Surely), of(Side::May));
        if x != y {
            return Some(format!("content ({c}, {k}) counts at {r:?} on every side, on some: the model {x:?}, perm {y:?}"));
        }
    }
    None
}
