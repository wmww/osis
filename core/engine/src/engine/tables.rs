//! The verdict tables a transaction's end acts on (notes/engine-verdicts.md, The tables), each
//! declared once here: the struct, its construction and the check that a move between
//! transactions owes one (`Tables::may_be_due`) all come from this list, so no table is missing
//! from any of them. The pend and loose records tables act outside a transaction
//! (`Engine::settle_outside`) and are not among them.

use super::{Core, State, Tx};
use osis_base::memo::Verdicts;

/// What the table at `slot` gives to act on now (`Verdicts::due`), each key with its verdict. The table is out
/// while it judges, as a verdict reads the transaction.
pub(crate) fn judged<K: Ord + std::hash::Hash + Clone + std::fmt::Debug + Send + Sync + 'static, V: Clone + PartialEq + std::fmt::Debug>(
    tx: &mut Tx<'_>,
    slot: impl Fn(&mut Core) -> &mut Option<Verdicts<K, V>>,
    present: impl Fn(&mut Tx<'_>, &K) -> bool,
    judge: impl Fn(&mut Tx<'_>, &K) -> V,
    agrees: impl Fn(&mut Tx<'_>, &K, &V) -> bool,
) -> Vec<(K, V)> {
    let Some(mut t) = slot(tx.core).take() else { return Vec::new() };
    let out = t.due(tx, present, judge, agrees);
    *slot(tx.core) = Some(t);
    out
}

macro_rules! tables {
    ($($(#[$m:meta])* $f:ident: $t:ty = $make:expr;)*) => {
        /// Each out only while it judges (`judged`).
        #[derive(Clone, Default)]
        pub(crate) struct Tables {
            $($(#[$m])* pub(crate) $f: Option<$t>,)*
        }

        impl Tables {
            /// Every table, over the held state `st`.
            pub(crate) fn new(st: &State) -> Tables {
                Tables { $($f: Some($make(st)),)* }
            }

            /// Whether a table may give a key now (`Verdicts::may_be_due`): a move between
            /// transactions (`Engine::moved_between`) then owes a transaction.
            pub(crate) fn may_be_due(&self) -> bool {
                false $(|| self.$f.as_ref().is_some_and(|t| t.may_be_due()))*
            }

            /// What each table says of each subject (`Verdicts::standing`), by its name (tests).
            pub(crate) fn standing(&self) -> Vec<(&'static str, Vec<(String, String)>)> {
                vec![$((stringify!($f), self.$f.as_ref().map(|t| t.standing()).unwrap_or_default()),)*]
            }

            /// The tables a verdict of which read something that moved since it was judged
            /// (`Verdicts::moved`): the transaction's end runs again while any is
            /// (`Engine::run`), so no step's order leaves a key due for a later transaction.
            pub(crate) fn moved(&self) -> Vec<&'static str> {
                let mut out = Vec::new();
                $(if self.$f.as_ref().is_some_and(|t| t.moved()) {
                    out.push(stringify!($f));
                })*
                out
            }
        }
    };
}

tables! {
    /// The keeps table (`apply::walks::Keeps`), its subjects the kept blob walks.
    walk_keeps: crate::apply::walks::Keeps = |st: &State| crate::apply::walks::keeps(&st.ix.walks);
    /// The table of what fell to a lowering though this node had it in time (`flows::vouches`), its subjects the held commits.
    fallen: crate::flows::vouches::Table = |st: &State| crate::flows::vouches::table(&st.ix.commits);
    /// The same of what a succession takes by its date, its subjects the held successions.
    struck_dates: crate::flows::vouches::Dates = crate::flows::vouches::dates;
    /// The validity table (`apply::validity`), its subjects the held commits.
    validity: crate::apply::validity::Table = |st: &State| crate::apply::validity::table(&st.ix.commits);
    /// The purge grades table (`retention::purge`), its subjects the held requests.
    grades: crate::retention::purge::Grades = |st: &State| crate::retention::purge::grades_table(&st.ix.requests);
    /// The drop table (`retention::drops`), its subjects `Subjects::parts`.
    drops: crate::retention::drops::Table = |st: &State| crate::retention::drops::table(st.ix.drops.parts());
    /// The chains table (`retention::drops::Chains`), its subjects `Subjects::parts`.
    chains: crate::retention::drops::Chains = |st: &State| crate::retention::drops::chains(st.ix.drops.parts());
    /// The listing ends table (`engine::listing::Ends`), its subjects `Subjects::parts`.
    listing_ends: super::listing::Ends = |st: &State| super::listing::ends(st.ix.drops.parts());
    /// The handed table (`retention::handed`), its subjects `Indexes::handed`.
    handed: crate::retention::handed::Table = |st: &State| crate::retention::handed::table(&st.ix.handed);
    /// The reach table (`tree_refs::settle`), its subjects `FreedLinks::rows` by thing.
    reach: super::tree_refs::Table = |st: &State| super::tree_refs::table(st.ix.freed.rows().by());
    /// The freed table (`retention::freed`), its subjects `FreedLinks::rows`.
    freed: crate::retention::freed::Table = |st: &State| crate::retention::freed::table(st.ix.freed.rows());
    /// The re-snapshot table (`retention::resnapshots`), its subjects `Indexes::resnapshots_owed`.
    resnapshots: crate::retention::resnapshots::Table = |st: &State| crate::retention::resnapshots::table(&st.ix.resnapshots_owed);
    /// The asks table (`waits::missing`), its subjects `Indexes::lacking` and `Indexes::asks`.
    asks: crate::waits::missing::Table = |st: &State| crate::waits::missing::table(&st.ix);
    /// The redelivery table (`waits::redeliver`), its subjects the commits with blob rows and
    /// those named.
    redeliver: crate::waits::redeliver::Table = |st: &State| crate::waits::redeliver::table(&st.ix);
    /// The needed table (`retention::needed`), its subjects the things whose record or secrets
    /// are held and `Waits::judged`.
    needed: crate::retention::needed::Table = crate::retention::needed::table;
    /// The actors table (`crate::actors`), its subjects the actors held.
    actors: crate::actors::Table = crate::actors::table;
    /// The forgotten table (`apply::unindex`), its subjects `Indexes::forgotten`.
    forgotten: crate::apply::unindex::ForgottenTable = |st: &State| crate::apply::unindex::forgotten_table(&st.ix.forgotten);
    /// The names table (`retention::names`), its subjects the aspects of
    /// `Indexes::forgotten_names`.
    names: crate::retention::names::Table = |st: &State| crate::retention::names::table(&st.ix.forgotten_names);
    /// The may-write table (`retention::replace`), its subjects `Indexes::cover_waiting`.
    may_write: crate::retention::replace::Table = |st: &State| crate::retention::replace::table(st);
    /// The purge-on-replace table (`retention::replace`), its subjects the aspects of
    /// `Indexes::by_aspect`.
    none: crate::retention::replace::NoneTable = |st: &State| crate::retention::replace::none_table(&st.ix.on_replace);
    /// The trigger table (`retention::compact`), its subjects the aspects of `Indexes::by_aspect`.
    trigger: crate::retention::compact::Table = |st: &State| crate::retention::compact::table(&st.ix.by_aspect);
    /// The leaving table (`retention::leaving`), its subjects `Indexes::leave_from` and the
    /// aspects of `Indexes::by_aspect`.
    leaving: crate::retention::leaving::Table = |st: &State| crate::retention::leaving::table(&st.ix);
    /// The counted bodies table (`refs::bodies`), its subjects the held commits and those with bodies counted.
    ref_bodies: super::refs::bodies::Table = |st: &State| super::refs::bodies::table(&st.ix.commits, &st.ix.ref_bodies);
    /// The carriers table (`apply::carriers`), its subjects the pending set and the commits with
    /// carrier rows.
    carriers: crate::apply::carriers::Table = |st: &State| crate::apply::carriers::table(&st.ix.pending, &st.ix.carriers);
}
