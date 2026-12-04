//! Finding shared things (held_model::reconcile; notes/carriage-design.md): a reconnect after a
//! fixed churn costs the same at every held-set size under change-log, and grows with the smaller
//! set under min-list and range alike (a peer holding part of a server's set differs from it
//! for good, so range reconciliation cannot stop early).
use held_model::reconcile::*;

#[test]
fn a_reconnect_costs_the_change_under_a_change_log_alone() {
    let mut rows = vec![];
    for n in [1_000usize, 10_000, 100_000, 1_000_000] {
        for p in [100usize, 1_000, n / 2] {
            if p >= n {
                continue;
            }
            let [m, c, r] = scenario(0, n, p, 20);
            eprintln!("n {n:>8} p {p:>7}: first {:>9} B ({} trips) range {:>9} B ({} trips) | reconnect: min-list {:>9} B, change-log {:>5} B, range {:>9} B ({} trips)", m.0.bytes, m.0.trips, r.0.bytes, r.0.trips, m.1.bytes, c.1.bytes, r.1.bytes, r.1.trips);
            rows.push((n, p, m, c, r));
        }
    }
    let flat: Vec<usize> = rows.iter().map(|r| r.3 .1.bytes).collect();
    assert!(flat.windows(2).all(|w| w[0] == w[1]), "change-log reconnects are flat: {flat:?}");
    // Min-list pays the smaller set; range does no better under a lasting difference (every range
    // holding a peer's address differs), and it takes more round trips.
    let at = |n, p| rows.iter().find(|r| r.0 == n && r.1 == p).unwrap();
    assert!(at(1_000_000, 500_000).2 .1.bytes > 1000 * at(1_000_000, 500_000).3 .1.bytes);
    assert!(at(1_000_000, 500_000).4 .1.bytes >= at(1_000_000, 500_000).2 .1.bytes, "range saves nothing on a lasting difference");
}
