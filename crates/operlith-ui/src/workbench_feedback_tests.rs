use super::{WorkbenchFeedback, feedback_status};
use crate::pulse_ui::PulseStatus;

#[test]
fn feedback_distinguishes_waiting_failure_stale_and_cancelled() {
    let states = [
        (
            WorkbenchFeedback::Loading,
            "加载中",
            PulseStatus::Unavailable,
        ),
        (WorkbenchFeedback::Empty, "无结果", PulseStatus::Unavailable),
        (WorkbenchFeedback::Failed, "操作失败", PulseStatus::Failed),
        (WorkbenchFeedback::Stale, "数据过期", PulseStatus::Stale),
        (
            WorkbenchFeedback::Cancelled,
            "已取消",
            PulseStatus::Unavailable,
        ),
        (
            WorkbenchFeedback::Unavailable,
            "不可用",
            PulseStatus::Unavailable,
        ),
    ];
    for (state, label, style) in states {
        assert_eq!(feedback_status(state), (label, style));
    }
}
