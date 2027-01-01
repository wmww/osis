//! A parsed schema (spec/data-model.md §2, §10): types, aspects with purge-by, expiry and flags;
//! expansion of named types; validation.

use crate::types::{EnumType, Field, StructType, Type, is_reserved_name};
pub use osis_base::PurgeBy;
use osis_base::{Ak, Markers, Value};
use osis_crdt::Encoding;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// Most named-type expansions before a type must reach a structure (catches `type a = a;`).
const MAX_EXPAND: usize = 64;
/// Most nodes of a parametric type given its arguments (a chain of them can double it each step).
const MAX_TYPE_NODES: usize = 10_000;
/// Most nodes of the instances a validation walks, each kept (parametric types can multiply).
const MAX_NODES: usize = 100_000;
/// Most work of one parse, validation or check that the text can multiply: nodes built by expanding types, members
/// looked through by name.
pub(crate) const MAX_WORK: usize = 10_000_000;
/// Most parameters of a type: each use of one looks for it among them.
pub(crate) const MAX_PARAMS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schema {
    /// Bumped on every publish; for people and tools only: never on the wire, never attached to
    /// aspects.
    pub revision: u64,
    pub types: BTreeMap<String, TypeDef>,
    /// By AK.
    pub aspects: BTreeMap<String, AspectDef>,
    pub doc: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeDef {
    pub params: Vec<String>,
    pub body: Type,
    pub doc: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AspectDef {
    pub ty: Type,
    pub purge_by: PurgeBy,
    /// Default expiry, ms after the write (spec/history.md §9).
    pub expires: Option<u64>,
    pub doc: Option<String>,
}

/// No time is as late: the bound of every time and duration (spec/wire.md §4).
pub const FOREVER: u64 = i64::MAX as u64;

/// What a thing's setting keeps of an aspect's replaced writes (spec/history.md §3 The setting).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum History {
    /// Kept for good.
    Forever,
    /// Kept for this many ms after the write is replaced.
    AfterReplaced(u64),
}

/// Per-AK write defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub struct AspectDefaults {
    pub purge_by: PurgeBy,
    pub expires: Option<u64>,
}

/// A validation failure: the item (`type NAME`, `aspect AK`, `schema`) and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid {
    pub item: String,
    pub msg: String,
}

impl Schema {
    pub fn new(revision: u64) -> Schema {
        Schema { revision, types: BTreeMap::new(), aspects: BTreeMap::new(), doc: None }
    }

    /// Declares core AKs: the core schema (`Schema::validate` allows no mix). An app schema
    /// never does.
    pub fn declares_core(&self) -> bool {
        self.aspects.keys().any(|ak| crate::core_types::is_core_key(ak))
    }

    /// Write defaults for an AK this schema declares.
    pub fn defaults(&self, ak: &str) -> Option<AspectDefaults> {
        self.aspects.get(ak).map(|a| AspectDefaults { purge_by: a.purge_by, expires: a.expires })
    }

    /// What of this schema the aspects `aks` need: them, and the types theirs name, at any depth.
    pub fn only(&self, aks: &BTreeSet<&str>) -> Schema {
        let mut out = Schema::new(self.revision);
        out.aspects = self.aspects.iter().filter(|(k, _)| aks.contains(k.as_str())).map(|(k, a)| (k.clone(), a.clone())).collect();
        let mut todo: Vec<&Type> = self.aspects.iter().filter(|(k, _)| aks.contains(k.as_str())).map(|(_, a)| &a.ty).collect();
        while let Some(t) = todo.pop() {
            if let Type::Named(n, _) = t
                && let Some(d) = self.types.get(n).filter(|_| !out.types.contains_key(n))
            {
                out.types.insert(n.clone(), d.clone());
                todo.push(&d.body);
            }
            todo.extend(t.children());
        }
        out
    }

    /// How many arguments the named type (standard or declared) `n` takes, and its definition if declared.
    fn named(&self, n: &str, args: usize) -> Result<Option<&TypeDef>, String> {
        let (takes, def) = match n {
            "option" => (1, None),
            "markdown" | "timestamp" | "duration" | "date" | "localtime" => (0, None),
            _ => self.types.get(n).map(|d| (d.params.len(), Some(d))).ok_or_else(|| format!("unknown type {n}"))?,
        };
        if args == takes { Ok(def) } else { Err(format!("{n} takes {takes} type argument(s), got {args}")) }
    }

    /// One expansion step of a named type: a declared one without parameters is its body as declared (typed reads
    /// expand every node they walk), any other is built, its nodes added to `built`.
    fn instantiate(&self, n: &str, args: &[Type], built: &mut usize) -> Result<Cow<'_, Type>, String> {
        let t = match (self.named(n, args.len())?, args) {
            (None, [t]) => Type::option_body(t.clone()),
            (None, _) if n == "markdown" => Type::Text,
            (None, _) => Type::Int,
            (Some(def), []) => return Ok(Cow::Borrowed(&def.body)),
            (Some(def), _) => {
                // measured before it is built
                let args_size: Vec<_> = args.iter().map(|a| measure(a, &[], &[])).collect();
                let (nodes, depth) = measure(&def.body, &def.params, &args_size);
                if nodes > MAX_TYPE_NODES || depth > MAX_TYPE_DEPTH {
                    return Err(format!("{n} expands to too large a type"));
                }
                *built = built.saturating_add(defaults_size(&def.body));
                def.body.subst(&def.params, args)
            }
        };
        *built = built.saturating_add(measure(&t, &[], &[]).0);
        Ok(Cow::Owned(t))
    }

    /// Expands named types at the head until a structure (or a parameter of an enclosing
    /// definition). Fails on an unknown name, a wrong argument count or non-productive recursion.
    pub fn expand<'a>(&'a self, ty: &'a Type) -> Result<Cow<'a, Type>, String> {
        self.expand_counting(ty, &mut 0)
    }

    /// `expand`, adding to `built` the nodes it made: what a schema's own text can multiply, bounded by `MAX_WORK`.
    pub(crate) fn expand_counting<'a>(&'a self, ty: &'a Type, built: &mut usize) -> Result<Cow<'a, Type>, String> {
        let mut cur = Cow::Borrowed(ty);
        for _ in 0..MAX_EXPAND {
            let next = match cur.as_ref() {
                Type::Named(n, args) => self.instantiate(n, args, built)?,
                _ => return Ok(cur),
            };
            cur = next;
        }
        Err(format!("named type does not reach a structure within {MAX_EXPAND} expansions (alias chain too long, or recursion through aliases only)"))
    }

    /// Whether the type is `option<T>` (possibly through aliases).
    pub fn is_option(&self, ty: &Type) -> bool {
        let mut cur = Cow::Borrowed(ty);
        for _ in 0..MAX_EXPAND {
            let next = match cur.as_ref() {
                Type::Named(n, _) if n == "option" => return true,
                // a structure, which need not be built to be told from one
                Type::Named(n, _) if self.types.get(n).is_some_and(|d| !matches!(d.body, Type::Named(..) | Type::Param(_))) => return false,
                Type::Named(n, args) => self.instantiate(n, args, &mut 0),
                _ => return false,
            };
            let Ok(next) = next else { return false };
            cur = next;
        }
        false
    }

    /// Reader default of a field: the declared constant, else `none` for an `option` field.
    pub fn default_of(&self, f: &Field) -> Option<Value> {
        match &f.default {
            Some(d) => Some(d.clone()),
            None if self.is_option(&f.ty) => Some(Value::Enum(0, None)),
            None => None,
        }
    }

    /// Merge encoding writes at this type use (spec/crdt.md §3.1); `None` for `any`.
    pub fn encoding(&self, ty: &Type) -> Option<Encoding> {
        Some(match self.expand(ty).ok()?.as_ref() {
            Type::String | Type::Blob | Type::Bool | Type::Int | Type::Float | Type::Strong | Type::Weak | Type::Ref => Encoding::Register,
            Type::Any => return None,
            Type::Text => Encoding::Text,
            Type::List(_) => Encoding::List,
            Type::Set(_) => Encoding::Set,
            Type::Map(..) => Encoding::Map,
            Type::Struct(_) => Encoding::Struct,
            Type::Enum(_) => Encoding::Enum,
            Type::Counter(_) => Encoding::Counter,
            Type::Max(_) => Encoding::Max,
            Type::Min(_) => Encoding::Min,
            Type::Named(..) | Type::Param(_) => Encoding::Register,
        })
    }

    /// Every validation rule; empty when valid.
    pub fn validate(&self) -> Vec<Invalid> {
        let mut out = Vec::new();
        let mut bad = |item: &str, msg: String| out.push(Invalid { item: item.to_string(), msg });
        let big = |n: Option<u64>| n.is_some_and(|n| i64::try_from(n).is_err());
        if big(Some(self.revision)) {
            bad("schema", "revision out of range".into());
        }
        for (name, def) in &self.types {
            let item = format!("type {name}");
            if is_reserved_name(name) || !is_ident(name) {
                bad(&item, format!("invalid type name {name}"));
            }
            if def.params.len() > MAX_PARAMS {
                bad(&item, "too many type parameters".into());
                continue;
            }
            let mut seen = BTreeSet::new();
            for p in &def.params {
                if !seen.insert(p) || is_reserved_name(p) || self.types.contains_key(p) || !is_ident(p) {
                    bad(&item, format!("invalid or duplicate parameter {p}"));
                }
            }
            self.check_syntax(&def.body, &def.params, &mut |m| bad(&item, m));
        }
        for (name, msg) in self.irregular_recursion() {
            bad(&format!("type {name}"), msg);
        }
        let core = self.declares_core();
        // one AK per (tid, names, version): markers are not part of the name
        let mut unmarked: BTreeMap<(String, u64), &str> = BTreeMap::new();
        for (ak, def) in &self.aspects {
            let item = format!("aspect {ak}");
            let parsed = Ak::new(ak.as_str());
            let name = parsed.as_ref().map_or("", Ak::unmarked);
            if let Ok(a) = &parsed && let Some(other) = unmarked.insert((name.to_string(), a.version()), ak) {
                bad(&item, format!("differs from {other} only in markers: a change of markers takes a new version (spec/data-model.md §2)"));
            }
            let markers = match &parsed {
                Ok(_) if crate::core_types::is_core_key(ak) != core => {
                    bad(&item, "a schema declares core AKs (one name segment) only, or app AKs (two or more) only".into());
                    Markers::default()
                }
                Ok(a) => Ak::markers_of(a.as_str()),
                Err(_) => {
                    bad(&item, "invalid AK".into());
                    Markers::default()
                }
            };
            self.check_syntax(&def.ty, &[], &mut |m| bad(&item, m));
            if big(def.expires) {
                bad(&item, "time out of range".into());
            }
            if def.expires == Some(0) {
                bad(&item, "expires must be positive".into());
            }
            if core && markers.ephemeral {
                bad(&item, "core aspects are durable".into());
            }
            // an ephemeral write is purgeable by its writer (spec/commits.md §2)
            if markers.ephemeral && def.purge_by != PurgeBy::default() {
                bad(&item, "an ephemeral aspect takes no purge_by".into());
            }
            // an ephemeral signal is held by nobody
            if markers.signal && markers.ephemeral && def.expires.is_some() {
                bad(&item, "an ephemeral signal is held by nobody: nothing to expire".into());
            }
        }
        // Semantic rules only on a syntactically sound schema with regular recursion (so the set
        // of named instances is finite); one walk shared by every root, memoized per instance.
        if !out.is_empty() {
            return out;
        }
        let mut sem = Sem { schema: self, heights: BTreeMap::new(), active: BTreeSet::new(), work: 0, built: 0, stopped: false };
        let roots = self
            .types
            .iter()
            .filter(|(_, d)| d.params.is_empty())
            .map(|(n, _)| (format!("type {n}"), Type::named(n)))
            .chain(self.aspects.iter().map(|(ak, d)| (format!("aspect {ak}"), d.ty.clone())));
        for (item, ty) in roots {
            let mut found = Vec::new();
            sem.walk(&ty, false, 0, &mut |m| found.push(m));
            out.extend(found.into_iter().map(|msg| Invalid { item: item.clone(), msg }));
            if sem.stopped {
                break;
            }
        }
        out
    }

    /// A reference to a type of its own recursive set of types must pass the referencing definition's
    /// parameters unchanged (regular recursion); otherwise expansion never repeats an instance.
    fn irregular_recursion(&self) -> Vec<(String, String)> {
        let edges: BTreeMap<&str, Vec<&str>> = self
            .types
            .iter()
            .map(|(n, d)| {
                let mut refs = Vec::new();
                named_refs(&d.body, &mut |r, _| {
                    if self.types.contains_key(r) {
                        refs.push(r);
                    }
                });
                (n.as_str(), refs)
            })
            .collect();
        let comp = sccs(&edges);
        let mut out = Vec::new();
        for (n, d) in &self.types {
            let own: Vec<Type> = d.params.iter().cloned().map(Type::Param).collect();
            named_refs(&d.body, &mut |r, args| {
                if comp.get(r).is_some_and(|c| Some(c) == comp.get(n.as_str())) && args != own.as_slice() {
                    out.push((n.clone(), format!("recursive reference {r}<..> must pass the parameters of {n} unchanged")));
                }
            });
        }
        out
    }

    /// Names resolve, argument counts match, parameters are in scope, IDs are consistent.
    fn check_syntax(&self, ty: &Type, params: &[String], bad: &mut dyn FnMut(String)) {
        match ty {
            Type::Named(n, args) => {
                if let Err(e) = self.named(n, args.len()) {
                    bad(e);
                }
            }
            Type::Param(p) if !params.contains(p) => bad(format!("unbound type parameter {p}")),
            Type::Struct(StructType { fields, reserved }) => {
                check_ids("field", fields.keys().copied(), reserved, fields.values().map(|f| &f.name), bad)
            }
            Type::Enum(EnumType { cases, reserved }) => check_ids("case", cases.keys().copied(), reserved, cases.values().map(|c| &c.name), bad),
            _ => {}
        }
        for c in ty.children() {
            self.check_syntax(c, params, bad);
        }
    }
}

/// Deepest nesting of a type, counted in structures (beyond it no value fits the depth limit).
pub(crate) const MAX_TYPE_DEPTH: usize = 256;

/// Wrapper rules, termination and nesting depth; named instances walked once per atomic context.
struct Sem<'s> {
    schema: &'s Schema,
    /// Height (structure levels below) per walked (instance, atomic).
    heights: BTreeMap<(String, bool), usize>,
    /// Instances on the current path: a repeat is a recursive reference (height 0 there).
    active: BTreeSet<(String, bool)>,
    /// Nodes of the instances built and walked so far.
    work: usize,
    /// Of `MAX_WORK`.
    built: usize,
    /// Too deep or too large: reported once, the walk stops.
    stopped: bool,
}

impl Sem<'_> {
    fn stop(&mut self, msg: &str, bad: &mut dyn FnMut(String)) -> usize {
        if !self.stopped {
            self.stopped = true;
            bad(msg.into());
        }
        0
    }

    /// Returns the type's height.
    fn walk(&mut self, ty: &Type, atomic: bool, depth: usize, bad: &mut dyn FnMut(String)) -> usize {
        if self.stopped {
            return 0;
        }
        if depth > MAX_TYPE_DEPTH {
            return self.stop("type nests too deeply", bad);
        }
        if let Type::Named(..) = ty {
            let key = (format!("{ty:?}"), atomic);
            if let Some(h) = self.heights.get(&key) {
                let h = *h;
                if depth + h > MAX_TYPE_DEPTH {
                    return self.stop("type nests too deeply", bad);
                }
                return h;
            }
            if self.active.contains(&key) {
                return 0;
            }
            let t = match self.schema.expand_counting(ty, &mut self.built) {
                Ok(t) => t,
                Err(e) => {
                    bad(e);
                    return 0;
                }
            };
            // a type as declared is walked once: only what is built multiplies
            if let Cow::Owned(t) = &t {
                self.work += measure(t, &[], &[]).0;
            }
            if self.work > MAX_NODES || self.built > MAX_WORK {
                return self.stop("schema expands too many type instances", bad);
            }
            self.active.insert(key.clone());
            let h = self.walk(&t, atomic, depth, bad);
            self.active.remove(&key);
            self.heights.insert(key, h);
            return h;
        }
        let d = depth + 1;
        let schema = self.schema;
        1 + match ty {
            Type::Counter(t) | Type::Max(t) | Type::Min(t) => {
                if atomic {
                    bad("encoding wrappers are not allowed in set elements or map keys".into());
                }
                match schema.expand(t).as_deref() {
                    Ok(Type::Int | Type::Float) => {}
                    Ok(_) => bad("counter, max and min take int or float".into()),
                    Err(e) => bad(e.clone()),
                }
                0
            }
            Type::Text if atomic => {
                bad("text is not allowed in set elements or map keys".into());
                0
            }
            Type::List(t) => self.walk(t, atomic, d, bad),
            Type::Set(t) => self.walk(t, true, d, bad),
            Type::Map(k, v) => self.walk(k, true, d, bad).max(self.walk(v, atomic, d, bad)),
            Type::Struct(st) => {
                let mut h = 0;
                for f in st.fields.values() {
                    h = h.max(self.walk(&f.ty, atomic, d, bad));
                    if self.stopped {
                        return 0;
                    }
                    if let Some(Err(e)) = f.default.as_ref().map(|v| crate::typed::validate_default(schema, v, &f.ty, &mut self.built)) {
                        bad(format!("default of field {} does not fit its type: {e}", f.name));
                    }
                }
                h
            }
            Type::Enum(en) => {
                let mut h = 0;
                for p in en.cases.values().filter_map(|c| c.payload.as_ref()) {
                    h = h.max(self.walk(p, atomic, d, bad));
                }
                h
            }
            Type::Param(p) => {
                bad(format!("unbound type parameter {p}"));
                0
            }
            _ => 0,
        }
    }
}

/// Nodes and nesting of `t` with its `params` replaced by arguments of sizes `args`.
fn measure(t: &Type, params: &[String], args: &[(usize, usize)]) -> (usize, usize) {
    if let Type::Param(p) = t
        && let Some(size) = params.iter().position(|q| q == p).and_then(|i| args.get(i))
    {
        return *size;
    }
    t.children().into_iter().map(|c| measure(c, params, args)).fold((1, 1), |(n, d), (cn, cd)| (n.saturating_add(cn), d.max(cd + 1)))
}

/// The size of the defaults in `t`, which an expansion copies with it.
fn defaults_size(t: &Type) -> usize {
    fn size(v: &Value) -> usize {
        1 + match v {
            Value::Str(s) => s.len() / 64,
            Value::Bytes(b) => b.len() / 64,
            Value::List(l) => l.iter().map(size).sum(),
            Value::Set(s) => s.iter().map(size).sum(),
            Value::Map(m) => m.iter().map(|(k, x)| size(k) + size(x)).sum(),
            Value::Enum(_, Some(p)) => size(p),
            _ => 0,
        }
    }
    let own = if let Type::Struct(st) = t { st.fields.values().filter_map(|f| f.default.as_ref()).map(size).sum() } else { 0 };
    own + t.children().into_iter().map(defaults_size).sum::<usize>()
}

/// Every `Named(name, args)` inside a type (arguments included).
pub(crate) fn named_refs<'a>(t: &'a Type, f: &mut dyn FnMut(&'a str, &'a [Type])) {
    if let Type::Named(n, a) = t {
        f(n, a);
    }
    t.children().into_iter().for_each(|c| named_refs(c, f));
}

/// Strongly connected components: component number per node. A node alone
/// without a self-edge gets its own component like any other; callers compare components.
pub(crate) fn sccs<'a>(edges: &BTreeMap<&'a str, Vec<&'a str>>) -> BTreeMap<&'a str, usize> {
    let next = |v: &str, i: usize| edges.get(v).and_then(|es| es.get(i)).copied();
    // every node after what it reaches, but for what reaches it back
    let (mut seen, mut order) = (BTreeSet::new(), Vec::new());
    for &s in edges.keys() {
        let mut path = if seen.insert(s) { vec![(s, 0)] } else { Vec::new() };
        while let Some((v, i)) = path.pop() {
            let Some(w) = next(v, i) else {
                order.push(v);
                continue;
            };
            path.push((v, i + 1));
            if seen.insert(w) {
                path.push((w, 0));
            }
        }
    }
    let mut back: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    edges.iter().flat_map(|(v, es)| es.iter().map(move |w| (*w, *v))).for_each(|(w, v)| back.entry(w).or_default().push(v));
    // the last left is in a component nothing else left reaches: what reaches it is that component
    let mut comp = BTreeMap::new();
    for (n, s) in order.into_iter().rev().enumerate() {
        let mut flood = vec![s];
        while let Some(v) = flood.pop() {
            if let std::collections::btree_map::Entry::Vacant(e) = comp.entry(v) {
                e.insert(n);
                flood.extend(back.get(v).into_iter().flatten());
            }
        }
    }
    comp
}

fn check_ids<'a>(
    what: &str,
    ids: impl Iterator<Item = u64>,
    reserved: &BTreeSet<u64>,
    items: impl Iterator<Item = &'a String>,
    bad: &mut dyn FnMut(String),
) {
    let ids: BTreeSet<u64> = ids.collect();
    for id in ids.intersection(reserved) {
        bad(format!("{what} ID {id} is both declared and reserved"));
    }
    for id in ids.union(reserved) {
        if i64::try_from(*id).is_err() {
            bad(format!("{what} ID {id} out of range"));
        }
    }
    let mut names = BTreeSet::new();
    for name in items {
        // `reserved` in an enum body starts a reservation
        if !names.insert(name) || !is_ident(name) || (what == "case" && name == "reserved") {
            bad(format!("invalid or duplicate {what} name {name}"));
        }
    }
}

pub(crate) fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some(ch) if ch.is_ascii_alphabetic() || ch == '_') && c.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}
