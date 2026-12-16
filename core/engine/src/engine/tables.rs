//! The verdict tables a transaction's end acts on (notes/engine-verdicts.md, The tables), each
//! declared once here: the struct, its construction and the check that a move between
//! transactions owes one (`Tables::may_be_due`) all come from this list, so no table is missing
//! from any of them. The pend and loose records tables act outside a transaction
//! (`Engine::settle_outside`) and are not among them.

use super::State;

macro_rules! tables {
    ($($(#[$m:meta])* $f:ident: $t:ty = $make:expr;)*) => {
        /// Each out only while it judges (`Option::take` in its settle).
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
    /// The paths table (`apply::paths`), its subjects the held split commits.
    paths: crate::apply::paths::Table = |st: &State| crate::apply::paths::table(&st.ix.commits);
    /// The retake table (`flows::retake`), its subjects `Indexes::untaken`.
    retake: crate::flows::RetakeTable = |st: &State| crate::flows::retake_table(&st.ix.untaken);
    /// The addenda gather table (`flows::addenda`), its subjects the held removals.
    addenda: crate::flows::addenda::Table = |st: &State| crate::flows::addenda::table(&st.ix.commits);
    /// The validity table (`apply::validity`), its subjects the held commits.
    validity: crate::apply::validity::Table = |st: &State| crate::apply::validity::table(&st.ix.commits);
    /// The purge rights table (`retention::purge`), its subjects the held commits.
    rights: crate::retention::purge::Rights = |st: &State| crate::retention::purge::rights_table(&st.ix.commits);
    /// The drop table (`retention::drops`), its subjects `Indexes::drops`.
    drops: crate::retention::drops::Table = |st: &State| crate::retention::drops::table(&st.ix.drops);
    /// The chains table (`retention::drops::Chains`), its subjects `Indexes::drops`.
    chains: crate::retention::drops::Chains = |st: &State| crate::retention::drops::chains(&st.ix.drops);
    /// The listing ends table (`engine::listing::Ends`), its subjects `Indexes::drops`.
    listing_ends: super::listing::Ends = |st: &State| super::listing::ends(&st.ix.drops);
    /// The handed table (`retention::handed`), its subjects `Indexes::handed`.
    handed: crate::retention::handed::Table = |st: &State| crate::retention::handed::table(&st.ix.handed);
    /// The reach table (`tree_refs::settle`), its subjects `Indexes::freed_rows` by thing.
    reach: super::tree_refs::Table = |st: &State| super::tree_refs::table(st.ix.freed_rows.by());
    /// The freed table (`retention::freed`), its subjects `Indexes::freed_rows`.
    freed: crate::retention::freed::Table = |st: &State| crate::retention::freed::table(&st.ix.freed_rows);
    /// The re-snapshot table (`retention::resnapshots`), its subjects `Indexes::resnapshots_owed`.
    resnapshots: crate::retention::resnapshots::Table = |st: &State| crate::retention::resnapshots::table(&st.ix.resnapshots_owed);
    /// The asks table (`sync::missing`), its subjects the held commits and `Indexes::asks`.
    asks: crate::sync::missing::Table = |st: &State| crate::sync::missing::table(&st.ix);
    /// The redelivery table (`sync::redeliver`), its subjects the commits with blob rows and
    /// those named.
    redeliver: crate::sync::redeliver::Table = |st: &State| crate::sync::redeliver::table(&st.ix);
    /// The needed table (`retention::needed`), its subjects the things whose record or secrets
    /// are held and `Indexes::needs_wait`.
    needed: crate::retention::needed::Table = crate::retention::needed::table;
    /// The forgotten table (`apply::unindex`), its subjects `Indexes::forgotten`.
    forgotten: crate::apply::unindex::ForgottenTable = |st: &State| crate::apply::unindex::forgotten_table(&st.ix.forgotten);
    /// The names table (`retention::names`), its subjects the aspects of
    /// `Indexes::forgotten_names`.
    names: crate::retention::names::Table = |st: &State| crate::retention::names::table(&st.ix.forgotten_names);
    /// The may-write table (`retention::replace`), its subjects `Indexes::cover_waiting`.
    may_write: crate::retention::replace::Table = |st: &State| crate::retention::replace::table(&st.ix.cover_waiting);
    /// The purge-on-replace table (`retention::replace`), its subjects the aspects of
    /// `Indexes::by_aspect`.
    none: crate::retention::replace::NoneTable = |st: &State| crate::retention::replace::none_table(&st.ix.on_replace);
    /// The trigger table (`retention::compact`), its subjects the aspects of `Indexes::by_aspect`.
    trigger: crate::retention::compact::Table = |st: &State| crate::retention::compact::table(&st.ix.by_aspect);
    /// The leaving table (`retention::leaving`), its subjects `Indexes::leave_from` and the
    /// aspects of `Indexes::by_aspect`.
    leaving: crate::retention::leaving::Table = |st: &State| crate::retention::leaving::table(&st.ix);
    /// The kept references table (`refs::kept`), its subjects the held commits and those with
    /// rows.
    kept_refs: super::refs::kept::Table = |st: &State| super::refs::kept::table(&st.ix.commits, &st.ix.kept_parts);
    /// The carriers table (`apply::carriers`), its subjects the pending set and the commits with
    /// carrier rows.
    carriers: crate::apply::carriers::Table = |st: &State| crate::apply::carriers::table(&st.ix.pending, &st.ix.carriers);
}
