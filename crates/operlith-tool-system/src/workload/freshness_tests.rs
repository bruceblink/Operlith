use super::*;

#[test]
fn sample_age_uses_the_collector_clock_and_recovers_after_a_new_snapshot() {
    let accepted = Instant::now();
    let snapshot = Snapshot {
        capture_finished_ns: 10_000_000_000,
        ..Snapshot::default()
    };
    let clock = Some((accepted, 10_250));
    assert_eq!(sample_age_ms_at(None, clock, accepted), None);
    assert_eq!(sample_age_ms_at(Some(&snapshot), None, accepted), None);
    assert_eq!(
        sample_age_ms_at(Some(&snapshot), clock, accepted),
        Some(250)
    );
    let later = accepted + Duration::from_secs(3);
    assert_eq!(sample_age_ms_at(Some(&snapshot), clock, later), Some(3_250));
    let recovered = Snapshot {
        capture_finished_ns: 13_000_000_000,
        ..Snapshot::default()
    };
    assert_eq!(
        sample_age_ms_at(Some(&recovered), Some((later, 13_100)), later),
        Some(100)
    );
}
