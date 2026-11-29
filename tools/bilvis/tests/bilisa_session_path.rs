//! bilisa_addi42: load → run → dispose → ratify through bilvis Session.

use bilvis::session::{Phase, Session};

#[test]
fn bilisa_addi42_run_dispose_ratify() {
    let mut s = Session::new();
    s.load("bilisa_addi42").expect("load");
    assert_eq!(s.snapshot().phase, Phase::Loaded);

    s.run(10_000).expect("run");
    assert_eq!(s.snapshot().phase, Phase::Halted);

    s.dispose().expect("dispose");
    assert_eq!(s.snapshot().phase, Phase::Disposed);

    s.ratify().expect("ratify");
    let snap = s.snapshot();
    assert_eq!(snap.phase, Phase::Ratified);
    assert_eq!(snap.decision.as_deref(), Some("RATIFIED"));
    assert_eq!(snap.isa, "bilisa");
}