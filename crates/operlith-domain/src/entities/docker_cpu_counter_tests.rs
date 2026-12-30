//! 相邻 Docker CPU 样本的时间和计数边界。

use super::DockerCpuCounters;
use chrono::{DateTime, Utc};

fn counters(seconds: i64, total: u64, system: u64, cpus: u64) -> DockerCpuCounters {
    DockerCpuCounters {
        read_at: DateTime::<Utc>::UNIX_EPOCH + chrono::Duration::seconds(seconds),
        total_usage: total,
        system_usage: system,
        online_cpus: cpus,
    }
}

#[test]
fn adjacent_cpu_samples_allow_zero_and_multiple_cores() {
    let previous = counters(10, 100, 1000, 18);
    assert_eq!(
        counters(11, 200, 2800, 18).percent_since(&previous),
        Some(100.0)
    );
    assert_eq!(
        counters(11, 300, 2800, 18).percent_since(&previous),
        Some(200.0)
    );
    assert_eq!(
        counters(11, 100, 2800, 18).percent_since(&previous),
        Some(0.0)
    );
}

#[test]
fn invalid_time_counts_or_core_count_do_not_produce_cpu_percent() {
    let previous = counters(10, 100, 1000, 18);
    for current in [
        counters(10, 200, 2800, 18),
        counters(9, 200, 2800, 18),
        counters(11, 99, 2800, 18),
        counters(11, 200, 999, 18),
        counters(11, 200, 1000, 18),
        counters(11, 200, 2800, 0),
        counters(11, 200, 2800, 4),
    ] {
        assert_eq!(current.percent_since(&previous), None);
    }
}
