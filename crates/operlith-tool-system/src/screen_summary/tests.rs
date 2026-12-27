use super::memory_metric_detail;
use crate::screen_data::compact_value;
use system_pulse_model::{Quantity, ReadingStatus, Sample};

#[::core::prelude::v1::test]
fn memory_metric_detail_preserves_long_failure_reason_with_compact_visible_status() {
    let reason = "cache read denied by the platform memory provider ".repeat(8);
    let sample = Sample {
        at_ms: 1,
        value: None,
        text: String::new(),
        unit: "GiB".into(),
        status: ReadingStatus::Unavailable,
        quantity: Quantity::Capacity,
        total: None,
        reason: Some(reason.clone()),
    };

    assert_eq!(compact_value(Some(&sample)), "不可用");
    let detail = memory_metric_detail(Some(&sample), "Measured channel on memory:host");
    assert!(detail.contains("不可用 · GiB"));
    assert!(detail.contains(&reason));
    assert!(detail.contains("Measured channel on memory:host"));
}
