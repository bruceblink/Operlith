//! 标签和任务通过实际 GPUI 控件操作，使用测试时钟驱动本地任务。

use std::time::Duration;

use super::*;
use crate::tasks::{TaskPhase, TaskTarget};

fn advance(visual: &mut VisualTestContext, millis: u64) {
    visual
        .executor()
        .advance_clock(Duration::from_millis(millis));
    visual.run_until_parked();
}

#[gpui_kit::test]
fn resource_tabs_are_reachable_and_close_to_neighbor_at_supported_sizes(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    for (width, height) in [(360.0, 640.0), (1024.0, 768.0), (1440.0, 900.0)] {
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        click(visual, "home-nav-develop");
        click(visual, "home-nav-data");
        for selector in [
            "home-tab-repo",
            "home-close-repo",
            "home-tab-database",
            "home-close-database",
            "home-footer",
        ] {
            assert_in_window(visual, selector, width, height);
        }
        click(visual, "home-tab-repo");
        assert_eq!(
            workbench.read_with(visual, |view, _| view.state.active),
            Some(Resource::Repo)
        );
        click(visual, "home-tab-database");
        click(visual, "home-nav-data");
        assert_eq!(
            workbench.read_with(visual, |view, _| view.state.tabs.len()),
            2
        );
        click(visual, "home-close-database");
        assert_eq!(
            workbench.read_with(visual, |view, _| view.state.active),
            Some(Resource::Repo)
        );
        let focus = workbench.read_with(visual, |view, _| {
            view.tab_focus[Resource::Repo.index()].clone()
        });
        assert!(visual.update(|window, _| focus.is_focused(window)));
        click(visual, "home-close-repo");
        assert_eq!(
            workbench.read_with(visual, |view, _| view.state.page),
            Page::Home
        );
    }
}

#[gpui_kit::test]
fn task_feedback_cancel_retry_and_resource_switch_share_records(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    visual.simulate_resize(size(px(360.0), px(640.0)));
    visual.run_until_parked();
    click(visual, "home-nav-data");
    click(visual, "home-refresh");
    let Some(key) = workbench.read_with(visual, |view, _| {
        view.state.tasks.latest().map(|task| task.key)
    }) else {
        unreachable!("刷新应创建任务");
    };
    assert_eq!(
        workbench.read_with(visual, |view, _| view
            .state
            .tasks
            .get(key)
            .map(|task| task.phase)),
        Some(TaskPhase::Waiting)
    );
    advance(visual, 200);
    assert_eq!(
        workbench.read_with(visual, |view, _| view
            .state
            .tasks
            .get(key)
            .map(|task| task.phase)),
        Some(TaskPhase::Running)
    );
    click(visual, "home-footer-activity");
    assert!(visual.debug_bounds("home-task-cancel").is_some());
    click(visual, "home-task-cancel");
    advance(visual, 4000);
    assert_eq!(
        workbench.read_with(visual, |view, _| view
            .state
            .tasks
            .get(key)
            .map(|task| task.phase)),
        Some(TaskPhase::Cancelled)
    );
    click(visual, "home-tab-database");
    click(visual, "home-refresh");
    let Some(second) = workbench.read_with(visual, |view, _| {
        view.state.tasks.latest().map(|task| task.key)
    }) else {
        unreachable!("第二次刷新应创建任务");
    };
    advance(visual, 200);
    click(visual, "home-nav-develop");
    advance(visual, 4000);
    assert_eq!(
        workbench.read_with(visual, |view, _| view
            .state
            .tasks
            .get(second)
            .map(|task| task.phase)),
        Some(TaskPhase::Failed)
    );
    click(visual, "home-footer-activity");
    click(visual, "home-footer-retry");
    let Some(retry) = workbench.read_with(visual, |view, _| {
        view.state.tasks.latest().map(|task| task.key)
    }) else {
        unreachable!("重试应创建任务");
    };
    assert_ne!(retry, second);
    advance(visual, 200);
    advance(visual, 4000);
    let Some(result) = workbench.read_with(visual, |view, _| view.state.tasks.get(retry).copied())
    else {
        unreachable!("重试任务应保留结果");
    };
    assert_eq!(result.target, TaskTarget::Resource(Resource::Database));
    assert_eq!(result.phase, TaskPhase::Succeeded);
    assert_eq!(
        workbench.read_with(visual, |view, _| view.state.page),
        Page::Activity
    );
}
