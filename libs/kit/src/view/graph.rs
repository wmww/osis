//! The window's dependency graph (notes/fast.md): one node type, a key, a value, a `Watch`
//! and a dirty flag. A view render is a node, `cx.memo(key, f)` is a node, and a local cell (`Local`)
//! is a node set from outside. A node runs when asked for while dirty; a node whose new value equals
//! its old stops propagation. `Cx`/`Reader` hold a node's scope, so what runs inside `f` is what it
//! depends on. Views on screen are marked (`view`): a mark on one queues it for the tree (`view/tree`).
//!
//! Dirty marks: a node's `Watch` queues its id when something it read reads otherwise, on osis's thread. `drain` turns the queue into marks (`Dirty` on the node, `Check` on what depends on
//! it). Asking for a `Check` node validates its dependencies in the order read: the first whose value
//! moved since this node ran makes it `Dirty`; none, and it is `Clean` without running.

use crate::store::Reader;
use crate::view::{WindowInner, WindowState};
use osis::{Result, Watch};
use std::any::{Any, TypeId};
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Debug;
use std::hash::{Hash, Hasher};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};

pub type NodeId = u64;

/// A view on screen (`Graph::view`), with what tells whether it changed.
pub struct Shown<V> {
    /// Differs from the last `Shown` of this node exactly when the value does.
    pub seq: u64,
    pub value: Rc<V>,
}

/// Work a window's graph did (`Graph::take_costs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Costs {
    /// View renders.
    pub renders: u64,
    /// Memo runs (a view's render is a run too; this is the rest).
    pub memo_runs: u64,
    /// List rows built (widgets made for an entry).
    pub rows: u64,
}

/// A node as a test reads it (`Graph::snapshot`).
#[derive(Clone, Debug)]
pub struct NodeReads {
    pub key: String,
    /// On screen.
    pub view: bool,
    /// Its own addresses, and how often its last run read each.
    pub reads: Vec<(String, u32)>,
    /// The nodes that read this one.
    pub dependents: Vec<String>,
}

/// A hashable, comparable key of any type (memos and reads key on what they read).
trait AnyKey: Any + Debug {
    fn dyn_hash(&self, h: &mut dyn Hasher);
    fn dyn_eq(&self, other: &dyn AnyKey) -> bool;
    fn as_any(&self) -> &dyn Any;
}

impl<T: Any + Debug + Hash + Eq> AnyKey for T {
    fn dyn_hash(&self, mut h: &mut dyn Hasher) {
        TypeId::of::<T>().hash(&mut h);
        self.hash(&mut h);
    }
    fn dyn_eq(&self, other: &dyn AnyKey) -> bool {
        other.as_any().downcast_ref::<T>() == Some(self)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Key(Box<dyn AnyKey>);

impl Hash for Key {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.0.dyn_hash(h);
    }
}
impl PartialEq for Key {
    fn eq(&self, other: &Key) -> bool {
        self.0.dyn_eq(other.0.as_ref())
    }
}
impl Eq for Key {}
impl Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Clean,
    /// A dependency's value may have moved.
    Check,
    Dirty,
}

type Compute = Rc<dyn Fn(&Reader) -> Result<Rc<dyn Any>>>;

struct Node {
    key: Rc<Key>,
    value: Option<Rc<dyn Any>>,
    /// Bumped when the value differs: what a dependent compares against what it last saw.
    seq: u64,
    state: State,
    running: bool,
    /// `None`: a local cell, set from outside.
    compute: Option<Compute>,
    eq: fn(&dyn Any, &dyn Any) -> bool,
    /// What listens to its reads, from its first run on.
    watch: Option<Rc<Watch>>,
    /// Dependencies in the order read, each with the seq it had.
    deps: Vec<(NodeId, u64)>,
    dependents: HashSet<NodeId>,
    /// On screen: a mark queues it (`pending`), and nothing else keeps it alive.
    view: bool,
}

fn eq_of<V: PartialEq + 'static>(a: &dyn Any, b: &dyn Any) -> bool {
    a.downcast_ref::<V>() == b.downcast_ref::<V>()
}

#[derive(Default)]
struct Inner {
    nodes: HashMap<NodeId, Node>,
    by_key: HashMap<Rc<Key>, NodeId>,
    next_id: NodeId,
    next_seq: u64,
    root: Option<NodeId>,
    /// Views marked since the tree last took them.
    pending: BTreeSet<NodeId>,
    /// Nodes that lost their last dependent; freed by `collect` unless asked for again.
    orphans: Vec<NodeId>,
}

/// Where osis's thread marks what reads otherwise.
struct Shared {
    queue: Mutex<Vec<NodeId>>,
    notify: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

/// A window's graph (`WindowState`).
pub struct Graph {
    inner: RefCell<Inner>,
    shared: Arc<Shared>,
    base: OnceCell<Reader>,
    log: RefCell<Option<Vec<String>>>,
    costs: std::cell::Cell<Costs>,
    window: RefCell<Weak<WindowInner>>,
}

impl Default for Graph {
    fn default() -> Graph {
        Graph { inner: RefCell::default(), shared: Arc::new(Shared { queue: Mutex::default(), notify: Mutex::default() }), base: OnceCell::new(), log: RefCell::default(), costs: std::cell::Cell::default(), window: RefCell::new(Weak::new()) }
    }
}

/// A node's place in the graph, held by the `Reader` running it.
#[derive(Clone)]
pub struct Scope {
    pub(crate) graph: Rc<Graph>,
    node: NodeId,
}

/// A piece of state not in osis, a node read like any other: scroll range, search query, the minute
/// tick. `name` is its key in the graph.
#[derive(Clone, Copy)]
pub struct Local<T: 'static> {
    name: &'static str,
    default: fn() -> T,
}

impl<T: 'static> Local<T> {
    pub const fn new(name: &'static str, default: fn() -> T) -> Local<T> {
        Local { name, default }
    }
}

impl Graph {
    /// What is called when a node goes dirty (something it read changed, on osis's thread, or a local cell was set).
    pub fn set_notify(&self, f: Arc<dyn Fn() + Send + Sync>) {
        *lock(&self.shared.notify) = Some(f);
    }

    fn notify(&self) {
        if let Some(f) = lock(&self.shared.notify).clone() {
            f();
        }
    }

    pub(crate) fn set_window(&self, w: Weak<WindowInner>) {
        *self.window.borrow_mut() = w;
    }

    /// The window this graph belongs to.
    pub(crate) fn window(&self) -> Option<WindowState> {
        self.window.borrow().upgrade().map(WindowState::from)
    }

    /// Records which keys run (tests' work counts), from now until `recorded` is taken.
    pub fn record(&self) {
        *self.log.borrow_mut() = Some(Vec::new());
    }

    /// The keys that ran since `record`.
    pub fn recorded(&self) -> Vec<String> {
        self.log.borrow_mut().take().unwrap_or_default()
    }

    /// The work done since the last call.
    pub fn take_costs(&self) -> Costs {
        self.costs.take()
    }

    /// One more list row was built.
    pub fn add_row(&self) {
        let mut c = self.costs.get();
        c.rows += 1;
        self.costs.set(c);
    }

    /// The node running now is a view's render (`renders`, not `memo_runs`).
    pub(crate) fn add_render(&self) {
        let mut c = self.costs.get();
        c.renders += 1;
        c.memo_runs = c.memo_runs.saturating_sub(1);
        self.costs.set(c);
    }

    /// Every computed node, as a test reads it.
    pub fn snapshot(&self) -> Vec<NodeReads> {
        let i = self.inner.borrow();
        let root = i.root;
        i.nodes
            .iter()
            .filter(|(id, n)| Some(**id) != root && n.compute.is_some())
            .map(|(_, n)| NodeReads {
                key: format!("{:?}", n.key),
                view: n.view,
                reads: n.watch.as_deref().map(osis::internals::read_counts).unwrap_or_default(),
                dependents: n.dependents.iter().filter_map(|d| i.nodes.get(d)).map(|d| format!("{:?}", d.key)).collect(),
            })
            .collect()
    }

    /// Nodes held (a test's view of what `collect` frees).
    pub fn len(&self) -> usize {
        self.inner.borrow().nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The base `Reader` scoped reads and runs start from.
    pub(crate) fn attach(&self, base: &Reader) {
        let _ = self.base.get_or_init(|| base.clone());
    }

    /// The node every root context depends by on what it asks for; what it depended on before no longer holds. Nothing runs
    /// it again, so it listens to no read of its own.
    pub(crate) fn begin(this: &Rc<Graph>, base: &Reader) -> Scope {
        this.attach(base);
        Graph::drain(this);
        let mut i = this.inner.borrow_mut();
        let root = match i.root {
            Some(r) => r,
            None => {
                let r = new_node(&mut i, "root".to_string(), None, eq_of::<()>);
                i.root = Some(r);
                r
            }
        };
        clear_deps(&mut i, root);
        drop(i);
        Scope { graph: this.clone(), node: root }
    }

    /// Moves what was queued into dirty marks.
    pub fn drain(this: &Rc<Graph>) {
        let q = std::mem::take(&mut *lock(&this.shared.queue));
        mark_dirty(&mut this.inner.borrow_mut(), &q);
    }

    /// The views marked since this was last called.
    pub(crate) fn take_pending(&self) -> BTreeSet<NodeId> {
        std::mem::take(&mut self.inner.borrow_mut().pending)
    }

    /// `key`'s value as a node on screen (it stays until `hide`): computed by `f` when it has to be.
    pub fn view<K, V>(this: &Rc<Graph>, key: K, f: impl Fn(&Reader) -> Result<V> + 'static) -> Result<Shown<V>>
    where
        K: Any + Debug + Hash + Eq,
        V: PartialEq + 'static,
    {
        let id = Graph::mount(this, key, f);
        Graph::shown(this, id)
    }

    /// The node of `key`, on screen (it stays until `hide`). It is there before it is first asked
    /// for, so one that fails is marked like any other when what it read recovers.
    pub fn mount<K, V>(this: &Rc<Graph>, key: K, f: impl Fn(&Reader) -> Result<V> + 'static) -> NodeId
    where
        K: Any + Debug + Hash + Eq,
        V: PartialEq + 'static,
    {
        let id = Graph::node(this, key, f);
        if let Some(n) = this.inner.borrow_mut().nodes.get_mut(&id) {
            n.view = true;
        }
        id
    }

    /// A node on screen, brought up to date.
    pub fn shown<V: 'static>(this: &Rc<Graph>, id: NodeId) -> Result<Shown<V>> {
        Graph::bring_up(this, id)?;
        let i = this.inner.borrow();
        let n = i.nodes.get(&id).ok_or_else(gone)?;
        let value = n.value.clone().ok_or_else(gone)?.downcast::<V>().map_err(|_| osis::Error::Invalid("a graph key of two value types".into()))?;
        Ok(Shown { seq: n.seq, value })
    }

    /// A view left the screen: it goes unless something still reads it.
    pub(crate) fn hide(&self, id: NodeId) {
        let mut i = self.inner.borrow_mut();
        if let Some(n) = i.nodes.get_mut(&id) {
            n.view = false;
            if n.dependents.is_empty() {
                i.orphans.push(id);
            }
        }
    }

    /// Frees what lost its last dependent and was not asked for since, its listeners with it.
    pub(crate) fn collect(&self) {
        let mut i = self.inner.borrow_mut();
        while let Some(id) = i.orphans.pop() {
            let free = i.root != Some(id) && i.nodes.get(&id).is_some_and(|n| n.dependents.is_empty() && !n.view && n.compute.is_some() && !n.running);
            if !free {
                continue;
            }
            clear_deps(&mut i, id);
            if let Some(n) = i.nodes.remove(&id) {
                i.by_key.remove(&*n.key);
            }
        }
    }

    /// The node of `key`, made with `f` if new.
    fn node<K, V>(this: &Rc<Graph>, key: K, f: impl Fn(&Reader) -> Result<V> + 'static) -> NodeId
    where
        K: Any + Debug + Hash + Eq,
        V: PartialEq + 'static,
    {
        let mut i = this.inner.borrow_mut();
        let k = Rc::new(Key(Box::new(key)));
        match i.by_key.get(&*k) {
            Some(&id) => id,
            None => {
                let compute: Compute = Rc::new(move |r: &Reader| Ok(Rc::new(f(r)?) as Rc<dyn Any>));
                insert_node(&mut i, k, Some(compute), eq_of::<V>)
            }
        }
    }

    /// The value of `key`, computed by `f` when it has to be; `parent` depends on it. A node asked
    /// for while it runs is a cycle: an error, nothing cached.
    pub(crate) fn get<K, V>(this: &Rc<Graph>, parent: &Scope, key: K, f: impl Fn(&Reader) -> Result<V> + 'static) -> Result<Rc<V>>
    where
        K: Any + Debug + Hash + Eq,
        V: PartialEq + 'static,
    {
        let id = Graph::node(this, key, f);
        if this.inner.borrow().nodes.get(&id).is_some_and(|n| n.running) {
            return Err(osis::Error::Invalid("a value that depends on itself".into()));
        }
        let up = Graph::bring_up(this, id);
        let mut i = this.inner.borrow_mut();
        // the dependency stands even when it failed: a parent that handles the error reruns with it
        let seq = i.nodes.get(&id).ok_or_else(gone)?.seq;
        add_dep(&mut i, parent.node, id, seq);
        up?;
        let value = i.nodes.get(&id).ok_or_else(gone)?.value.clone().ok_or_else(gone)?;
        drop(i);
        value.downcast::<V>().map_err(|_| osis::Error::Invalid("a graph key of two value types".into()))
    }

    /// Brings `id` up to date: validated, and run if that left it dirty.
    fn bring_up(this: &Rc<Graph>, id: NodeId) -> Result<()> {
        let state = |this: &Rc<Graph>| -> Result<(State, bool)> {
            let i = this.inner.borrow();
            let n = i.nodes.get(&id).ok_or_else(gone)?;
            Ok((n.state, n.running))
        };
        let (first, running) = state(this)?;
        if running {
            return Err(osis::Error::Invalid("a value that depends on itself".into()));
        }
        if first == State::Check {
            Graph::validate(this, id)?;
        }
        // after validating `Check` is an answer too: settled, over a failure it handled
        if state(this)?.0 == State::Dirty { Graph::run(this, id) } else { Ok(()) }
    }

    /// A `Check` node: `Dirty` if a dependency it saw has moved or failed, else `Clean`.
    fn validate(this: &Rc<Graph>, id: NodeId) -> Result<()> {
        let deps = {
            let i = this.inner.borrow();
            i.nodes.get(&id).ok_or_else(gone)?.deps.clone()
        };
        for (d, seen) in deps {
            let up = Graph::bring_up(this, d);
            let mut i = this.inner.borrow_mut();
            if up.is_err() || i.nodes.get(&d).ok_or_else(gone)?.seq != seen {
                i.nodes.get_mut(&id).ok_or_else(gone)?.state = State::Dirty;
                return Ok(());
            }
        }
        settle(&mut this.inner.borrow_mut(), id);
        Ok(())
    }

    /// Runs a node's computation under its scope; an equal value keeps the seq (dependents stay).
    fn run(this: &Rc<Graph>, id: NodeId) -> Result<()> {
        let base = this.base.get().cloned().ok_or_else(gone)?;
        let (compute, watch, eq) = {
            let mut i = this.inner.borrow_mut();
            let n = i.nodes.get_mut(&id).ok_or_else(gone)?;
            n.running = true;
            let Some(c) = n.compute.clone() else {
                n.running = false;
                n.state = State::Clean;
                return Ok(());
            };
            let mut counts = this.costs.get();
            counts.memo_runs += 1;
            this.costs.set(counts);
            if let Some(l) = this.log.borrow_mut().as_mut() {
                l.push(format!("{:?}", n.key));
            }
            (c, n.watch.get_or_insert_with(|| Rc::new(watch(&this.shared, base.osis(), id))).clone(), n.eq)
        };
        let scope = Scope { graph: this.clone(), node: id };
        let out = watch.read(|r| {
            // (it may run again)
            clear_deps(&mut this.inner.borrow_mut(), id);
            compute(&base.scoped(r, scope.clone()))
        });
        let mut i = this.inner.borrow_mut();
        i.next_seq += 1;
        let seq = i.next_seq;
        let n = i.nodes.get_mut(&id).ok_or_else(gone)?;
        n.running = false;
        let v = match out {
            Ok(v) => v,
            Err(e) => {
                n.state = State::Dirty;
                return Err(e);
            }
        };
        let changed = n.value.as_deref().is_none_or(|old| !eq(old, &*v));
        if changed {
            n.value = Some(v);
            n.seq = seq;
        }
        settle(&mut i, id);
        Ok(())
    }

    /// A local cell's value (`Local::default` until set); `parent` depends on it. `at` names one
    /// cell of many under the same name (a list's window, by its path); `""` for a cell of one.
    pub(crate) fn local<T: Clone + PartialEq + 'static>(this: &Rc<Graph>, parent: &Scope, cell: Local<T>, at: &str) -> Result<T> {
        let id = {
            let mut i = this.inner.borrow_mut();
            local_node::<T>(&mut i, cell.name, at, cell.default)
        };
        let mut i = this.inner.borrow_mut();
        let (v, seq) = {
            let n = i.nodes.get(&id).ok_or_else(gone)?;
            (n.value.clone().ok_or_else(gone)?, n.seq)
        };
        add_dep(&mut i, parent.node, id, seq);
        v.downcast::<T>().map(|v| (*v).clone()).map_err(|_| osis::Error::Invalid("a local cell of two types".into()))
    }

    /// A local cell's value, read outside any node (the shell).
    pub fn peek<T: Clone + PartialEq + 'static>(&self, cell: Local<T>) -> T {
        self.peek_at(cell, "")
    }

    /// The `at` cell of a many-celled local, read outside any node.
    pub fn peek_at<T: Clone + PartialEq + 'static>(&self, cell: Local<T>, at: &str) -> T {
        let mut i = self.inner.borrow_mut();
        let id = local_node::<T>(&mut i, cell.name, at, cell.default);
        i.nodes.get(&id).and_then(|n| n.value.as_deref()).and_then(|v| v.downcast_ref::<T>()).cloned().unwrap_or_else(|| (cell.default)())
    }

    /// Sets a local cell; what read it goes dirty when the value differs.
    pub fn set_local<T: Clone + PartialEq + 'static>(&self, cell: Local<T>, v: T) {
        self.set_local_at(cell, "", v);
    }

    /// Sets the `at` cell of a many-celled local.
    pub fn set_local_at<T: Clone + PartialEq + 'static>(&self, cell: Local<T>, at: &str, v: T) {
        let mut i = self.inner.borrow_mut();
        let id = local_node::<T>(&mut i, cell.name, at, cell.default);
        i.next_seq += 1;
        let seq = i.next_seq;
        let Some(n) = i.nodes.get_mut(&id) else { return };
        if n.value.as_deref().is_some_and(|old| old.downcast_ref::<T>() == Some(&v)) {
            return;
        }
        n.value = Some(Rc::new(v));
        n.seq = seq;
        mark_dependents(&mut i, &[id]);
        drop(i);
        self.notify();
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn gone() -> osis::Error {
    osis::Error::Invalid("a graph node swept while in use".into())
}

/// A watch for node `id`: it marks the node once what its run read reads otherwise.
fn watch(shared: &Arc<Shared>, db: &osis::Osis, id: NodeId) -> Watch {
    let (s, mut first) = (shared.clone(), true);
    db.watch(move |_| {
        // (the call each watch begins with: the node is being run)
        if std::mem::take(&mut first) {
            return;
        }
        // one wake for all that is queued
        let asked = {
            let mut q = lock(&s.queue);
            q.push(id);
            q.len() > 1
        };
        if let Some(f) = lock(&s.notify).clone().filter(|_| !asked) {
            f();
        }
    })
}

fn insert_node(i: &mut Inner, key: Rc<Key>, compute: Option<Compute>, eq: fn(&dyn Any, &dyn Any) -> bool) -> NodeId {
    i.next_id += 1;
    let id = i.next_id;
    i.by_key.insert(key.clone(), id);
    i.nodes.insert(id, Node { key, value: None, seq: 0, state: State::Dirty, running: false, compute, eq, watch: None, deps: Vec::new(), dependents: HashSet::new(), view: false });
    id
}

fn new_node(i: &mut Inner, name: String, compute: Option<Compute>, eq: fn(&dyn Any, &dyn Any) -> bool) -> NodeId {
    insert_node(i, Rc::new(Key(Box::new(("node", name)))), compute, eq)
}

fn local_node<T: Clone + PartialEq + 'static>(i: &mut Inner, name: &'static str, at: &str, default: fn() -> T) -> NodeId {
    let k = Rc::new(Key(Box::new(("local", name, at.to_string()))));
    if let Some(&id) = i.by_key.get(&*k) {
        return id;
    }
    let id = insert_node(i, k, None, eq_of::<T>);
    if let Some(n) = i.nodes.get_mut(&id) {
        n.value = Some(Rc::new(default()));
        n.state = State::Clean;
    }
    id
}

/// Done computing: `Clean`, unless a dependency whose failure it handled is still not (`Check`, so
/// it is asked again). A node is never `Clean` over one that is not.
fn settle(i: &mut Inner, id: NodeId) {
    let clean = i.nodes.get(&id).is_some_and(|n| n.deps.iter().all(|(d, _)| i.nodes.get(d).is_none_or(|x| x.state == State::Clean)));
    if let Some(n) = i.nodes.get_mut(&id) {
        n.state = if clean { State::Clean } else { State::Check };
    }
}

fn clear_deps(i: &mut Inner, id: NodeId) {
    let Some(n) = i.nodes.get_mut(&id) else { return };
    for (d, _) in std::mem::take(&mut n.deps) {
        let Some(x) = i.nodes.get_mut(&d) else { continue };
        x.dependents.remove(&id);
        if x.dependents.is_empty() {
            i.orphans.push(d);
        }
    }
}

fn add_dep(i: &mut Inner, parent: NodeId, child: NodeId, seq: u64) {
    if let Some(n) = i.nodes.get_mut(&parent) {
        n.deps.push((child, seq));
    }
    if let Some(n) = i.nodes.get_mut(&child) {
        n.dependents.insert(parent);
    }
}

fn mark_dirty(i: &mut Inner, ids: &[NodeId]) {
    for &id in ids {
        let Some(n) = i.nodes.get_mut(&id) else { continue };
        n.state = State::Dirty;
        if n.view {
            i.pending.insert(id);
        }
    }
    mark_dependents(i, ids);
}

/// Everything that depends on `ids`, recursively: `Check` unless it is already not `Clean`, and
/// queued if on screen. The walk goes past a node already marked: one left so by a failure heads a
/// chain that nothing has queued. Each node once.
fn mark_dependents(i: &mut Inner, ids: &[NodeId]) {
    let mut seen = HashSet::new();
    let mut todo: Vec<NodeId> = ids.iter().filter_map(|id| i.nodes.get(id)).flat_map(|n| n.dependents.iter().copied()).collect();
    while let Some(d) = todo.pop() {
        if !seen.insert(d) {
            continue;
        }
        let Some(n) = i.nodes.get_mut(&d) else { continue };
        if n.state == State::Clean {
            n.state = State::Check;
        }
        let view = n.view;
        todo.extend(n.dependents.iter().copied());
        if view {
            i.pending.insert(d);
        }
    }
}
