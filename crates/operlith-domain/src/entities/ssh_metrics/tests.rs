use super::*;

fn baseline() -> Counters {
    Counters {
        source: 1,
        generation: 1,
        sequence: 3,
        uptime: Duration::from_secs(10),
        cpu: Some([100; 8]),
        network: Some([1_000, 2_000]),
    }
}

fn next() -> Counters {
    Counters {
        sequence: 4,
        uptime: Duration::from_millis(12_500),
        cpu: Some([112, 100, 108, 170, 105, 100, 100, 105]),
        network: Some([3_560, 2_000]),
        ..baseline()
    }
}

#[test]
fn uses_remote_elapsed_time_and_excludes_wait_and_steal_from_execution() {
    let result = next().since(Some(&baseline()));
    assert_eq!(result.execution_percent, Ok(20.0));
    assert_eq!(result.bytes_per_second, Ok([1024.0, 0.0]));
}

#[test]
fn invalid_intervals_never_imply_idle() {
    let prev = baseline();
    assert_eq!(next().since(None), Rates::gap(Gap::FirstSample));
    for (current, reason) in [
        (
            Counters {
                source: 2,
                ..next()
            },
            Gap::SourceChanged,
        ),
        (
            Counters {
                generation: 2,
                ..next()
            },
            Gap::SourceChanged,
        ),
        (
            Counters {
                sequence: 3,
                ..next()
            },
            Gap::Discontinuous,
        ),
        (
            Counters {
                sequence: 5,
                ..next()
            },
            Gap::Discontinuous,
        ),
        (
            Counters {
                uptime: prev.uptime,
                ..next()
            },
            Gap::Clock,
        ),
        (
            Counters {
                uptime: Duration::ZERO,
                ..next()
            },
            Gap::Clock,
        ),
    ] {
        assert_eq!(current.since(Some(&prev)), Rates::gap(reason));
    }
}

#[test]
fn fields_fail_independently() {
    let prev = baseline();
    let mut current = next();
    current.network = Some([999, 3_000]);
    assert_eq!(current.since(Some(&prev)).bytes_per_second, Err(Gap::Reset));
    assert_eq!(current.since(Some(&prev)).execution_percent, Ok(20.0));
    current.network = None;
    assert_eq!(
        current.since(Some(&prev)).bytes_per_second,
        Err(Gap::Missing)
    );
    current = next();
    current.cpu = Some([112, 100, 108, 170, 99, 100, 100, 105]);
    assert_eq!(
        current.since(Some(&prev)).execution_percent,
        Err(Gap::Reset)
    );
    assert_eq!(
        current.since(Some(&prev)).bytes_per_second,
        Ok([1024.0, 0.0])
    );
    current.cpu = prev.cpu;
    assert_eq!(
        current.since(Some(&prev)).execution_percent,
        Err(Gap::NoTicks)
    );
    current.cpu = None;
    assert_eq!(
        current.since(Some(&prev)).execution_percent,
        Err(Gap::Missing)
    );
}

#[test]
fn differences_are_exact_before_float_conversion() {
    let mut prev = baseline();
    prev.cpu = Some([0; 8]);
    prev.network = Some([u64::MAX - 1, 0]);
    let mut current = next();
    current.cpu = Some([u64::MAX; 8]);
    current.network = Some([u64::MAX, 0]);
    let result = current.since(Some(&prev));
    assert_eq!(result.execution_percent, Ok(62.5));
    assert_eq!(result.bytes_per_second, Ok([0.4, 0.0]));
    prev.sequence = u64::MAX;
    current.sequence = 0;
    assert_eq!(current.since(Some(&prev)), Rates::gap(Gap::Discontinuous));
}

fn stamped(sequence: u64, started: u64) -> TimedCounters {
    TimedCounters {
        counters: Counters {
            sequence,
            uptime: Duration::from_secs(started),
            cpu: Some([sequence; 8]),
            network: Some([sequence * 100, sequence * 50]),
            ..baseline()
        },
        started: Duration::from_secs(started),
    }
}

#[test]
fn buffered_samples_do_not_refresh_the_display_or_bridge_a_gap() {
    let period = Duration::from_secs(5);
    let now = Duration::from_secs(25);
    for seq in 1..=3 {
        assert_eq!(
            stamped(seq, seq * 5).live_rates(None, now, period),
            Err(Freshness::Expired)
        );
    }
    let previous = stamped(3, 15);
    let last = stamped(4, 20);
    assert_eq!(
        last.live_rates(Some(&previous), now, period),
        Err(Freshness::Expired)
    );
    let current = stamped(5, 25);
    assert_eq!(
        current.live_rates(Some(&last), now, period),
        Ok(Rates {
            bytes_per_second: Ok([20.0, 10.0]),
            execution_percent: Ok(62.5),
        })
    );
    assert_eq!(current.check_age(Duration::from_secs(34), period), Ok(()));
    assert_eq!(
        current.check_age(Duration::from_secs(35), period),
        Err(Freshness::Expired)
    );
}

#[test]
fn reject_invalid_timing_without_confusing_it_with_zero_activity() {
    let now = Duration::from_secs(10);
    let current = stamped(2, 10);
    assert_eq!(
        current.live_rates(None, now, Duration::ZERO),
        Err(Freshness::InvalidPeriod)
    );
    assert_eq!(
        current.live_rates(None, now, Duration::MAX),
        Err(Freshness::InvalidPeriod)
    );
    assert_eq!(
        stamped(3, 15).live_rates(None, now, now),
        Err(Freshness::Clock)
    );
    assert_eq!(
        current.live_rates(Some(&stamped(1, 10)), now, now),
        Err(Freshness::Clock)
    );
    assert_eq!(
        current.live_rates(None, now, now),
        Ok(Rates::gap(Gap::FirstSample))
    );
}

#[test]
fn late_frames_cannot_replace_the_active_baseline() {
    let period = Duration::from_secs(5);
    let frame = |counters, seconds| TimedCounters {
        counters,
        started: Duration::from_secs(seconds),
    };
    for generation in 1..=100 {
        let mut stream = MetricStream::new(1, generation);
        let current = Counters {
            generation,
            ..baseline()
        };
        let now = Duration::from_secs(12);
        assert_eq!(
            stream.accept(frame(current, 10), now, period),
            Ok(Rates::gap(Gap::FirstSample))
        );
        let newer = Counters {
            generation,
            ..next()
        };
        for foreign in [
            Counters { source: 2, ..newer },
            Counters {
                generation: generation - 1,
                ..newer
            },
        ] {
            assert_eq!(
                stream.accept(frame(foreign, 11), now, period),
                Err(RejectedSample::WrongOwner)
            );
        }
        for stale in [
            frame(
                Counters {
                    sequence: 2,
                    ..newer
                },
                11,
            ),
            frame(
                Counters {
                    sequence: 3,
                    ..newer
                },
                11,
            ),
            frame(
                Counters {
                    sequence: 6,
                    ..current
                },
                11,
            ),
            frame(newer, 10),
        ] {
            assert_eq!(
                stream.accept(stale, now, period),
                Err(RejectedSample::OutOfOrder)
            );
        }
        let next = newer;
        assert_eq!(
            stream.accept(frame(next, 12), now, period),
            Ok(next.since(Some(&current)))
        );
    }
}

#[test]
fn expired_baseline_restarts_without_bridging_the_gap() {
    let mut stream = MetricStream::new(1, 1);
    let p = Duration::from_secs(5);
    let first = TimedCounters {
        counters: baseline(),
        started: Duration::ZERO,
    };
    let second = TimedCounters {
        counters: next(),
        started: p * 2,
    };
    assert_eq!(
        stream.accept(first, p * 2, p),
        Err(RejectedSample::InvalidTime(Freshness::Expired))
    );
    assert_eq!(stream.accept(first, p, p), Ok(Rates::gap(Gap::FirstSample)));
    assert_eq!(
        stream.accept(second, p * 2, p),
        Ok(Rates::gap(Gap::FirstSample))
    );
    let third = TimedCounters {
        counters: Counters {
            sequence: 5,
            uptime: Duration::from_secs(18),
            ..next()
        },
        started: p * 3,
    };
    assert_eq!(
        stream
            .accept(third, p * 3, p)
            .map(|rates| rates.bytes_per_second),
        Ok(Ok([0.0; 2]))
    );
}
