//! Explicit synthetic process workloads for the existing system view.
use gpui_kit::{App, Entity, Window};
use operlith_tool_system::{ProcessWorkloadSize, SystemView};

fn size(page: &str) -> Option<ProcessWorkloadSize> {
    match page {
        "system-process-1k" => Some(ProcessWorkloadSize::OneThousand),
        "system-process-10k" => Some(ProcessWorkloadSize::TenThousand),
        _ => None,
    }
}

pub(super) fn is_workload(page: &str) -> bool {
    size(page).is_some()
}

pub(super) fn view(page: &str, window: &mut Window, cx: &mut App) -> Entity<SystemView> {
    match size(page) {
        Some(size) => operlith_tool_system::create_process_workload_view(size, window, cx),
        None => operlith_tool_system::create_system_view(window, cx),
    }
}
