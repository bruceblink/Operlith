//! 工作台标签和合成任务的状态回归。

use super::{
    HomeState, Page, Resource,
    tasks::{TaskBook, TaskPhase, TaskTarget},
};

#[test]
fn resource_tabs_restore_context_and_close_to_neighbor() {
    let mut state = HomeState::default();
    state.open_resource(Resource::Repo);
    state.open_resource(Resource::Database);
    assert_eq!(state.selected, Some(Resource::Database));
    state.open_resource(Resource::Repo);
    assert_eq!(state.selected, Some(Resource::Repo));
    assert_eq!(state.tabs.len(), 2);
    assert_eq!(state.active, Some(Resource::Repo));
    state.navigate(Page::Activity);
    state.open_resource(Resource::Database);
    assert_eq!(state.selected, Some(Resource::Database));
    state.close_resource(Resource::Database);
    assert_eq!(state.active, Some(Resource::Repo));
    assert_eq!(state.selected, Some(Resource::Repo));
    state.close_resource(Resource::Repo);
    assert_eq!(state.page, Page::Home);
    assert_eq!(state.active, None);
    assert!(state.tabs.is_empty());
}

#[test]
fn closing_background_tab_does_not_change_current_resource() {
    let mut state = HomeState::default();
    state.open_resource(Resource::Repo);
    state.open_resource(Resource::Database);
    state.close_resource(Resource::Repo);
    assert_eq!(state.active, Some(Resource::Database));
    assert_eq!(state.page, Page::Data);
}

#[test]
fn tasks_reject_late_results_and_retry_only_the_failed_attempt() {
    let mut tasks = TaskBook::default();
    let first = tasks.start(TaskTarget::Resource(Resource::Database));
    assert!(tasks.begin(first));
    assert!(tasks.finish(first));
    assert_eq!(
        tasks.get(first).map(|task| task.phase),
        Some(TaskPhase::Failed)
    );
    let retry = tasks.retry(first).expect("failed attempt can be retried");
    assert_ne!(first, retry);
    assert!(tasks.begin(retry));
    let other = tasks.start(TaskTarget::Resource(Resource::Repo));
    assert!(tasks.begin(other));
    assert!(tasks.cancel(retry));
    assert!(!tasks.finish(first));
    assert!(!tasks.finish(retry));
    assert!(tasks.finish(other));
    assert_eq!(
        tasks.get(retry).map(|task| task.phase),
        Some(TaskPhase::Cancelled)
    );
    assert_eq!(
        tasks.get(other).map(|task| task.phase),
        Some(TaskPhase::Succeeded)
    );
    assert!(
        tasks
            .get(other)
            .and_then(|task| task.result_summary())
            .is_some_and(|result| result.contains(Resource::Repo.description()))
    );
    assert!(
        tasks
            .get(retry)
            .and_then(|task| task.result_summary())
            .is_none()
    );
    assert!(tasks.retry(retry).is_none());
}

#[test]
fn queued_tasks_can_be_cancelled_without_becoming_running() {
    let mut tasks = TaskBook::default();
    let key = tasks.start(TaskTarget::Page(Page::Home));
    assert_eq!(
        tasks.get(key).map(|task| task.phase),
        Some(TaskPhase::Waiting)
    );
    assert!(tasks.cancel(key));
    assert!(!tasks.begin(key));
    assert!(!tasks.finish(key));
}
