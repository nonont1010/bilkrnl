//! BilISA jobs: load → run → dispose → ratify through bilvis Session.

use bilvis::session::{Phase, Session};

fn run_dispose_ratify(job: &str) {
    let mut s = Session::new();
    s.load(job).expect("load");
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

#[test]
fn bilisa_addi42_run_dispose_ratify() {
    run_dispose_ratify("bilisa_addi42");
}

#[test]
fn bilisa_pack8_run_dispose_ratify() {
    run_dispose_ratify("bilisa_pack8");
}

#[test]
fn bilisa_dotpack_run_dispose_ratify() {
    run_dispose_ratify("bilisa_dotpack");
}
