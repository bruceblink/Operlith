use super::{HomeState, Page, Resource};

#[test]
fn filtering_preserves_explicit_selection_until_opened() {
    let mut state = HomeState::default();
    state.set_query("  POSTGRESQL SQL sample  ");
    assert_eq!(state.matching(), vec![Resource::Database]);
    assert_eq!(state.effective(), Some(Resource::Database));
    assert_eq!(state.selected, Some(Resource::Repo));
    state.set_query("");
    assert_eq!(state.effective(), Some(Resource::Repo));
    state.set_query("postgresql");
    assert_eq!(state.effective().map(Resource::route), Some(Page::Data));
    state.navigate(Page::Data);
    assert_eq!(state.page, Page::Data);
    assert_eq!(state.selected, Some(Resource::Database));
    assert!(state.query.is_empty());
}

#[test]
fn unmatched_search_cannot_open_or_select_hidden_resource() {
    let mut state = HomeState::default();
    state.set_query("no match");
    state.select(Resource::Host);
    assert_eq!(state.effective().map(Resource::route), None);
    assert_eq!(state.page, Page::Home);
    assert_eq!(state.selected, Some(Resource::Repo));
    assert_eq!(state.effective(), None);
}

#[test]
fn activity_remains_bounded_and_keeps_resource_actions() {
    let mut state = HomeState::default();
    state.navigate(Page::Data);
    let opened = state.activity[0].clone();
    state.navigate(Page::Activity);
    assert_eq!(state.activity[0], opened);
    for index in 0..75 {
        state.record(format!("Event {index}"));
    }
    assert_eq!(state.activity.len(), 50);
    assert_eq!(state.activity[0], "Event 74");
}

#[test]
fn status_tracks_selection_and_refresh_until_search_or_navigation() {
    let mut state = HomeState::default();
    assert_eq!(state.status, None);
    state.select(Resource::Database);
    assert_eq!(
        state.status.as_deref(),
        Some("Selected Atlas test · PostgreSQL")
    );

    state.set_query("postgresql");
    assert_eq!(state.status, None);
    state.tasks.start(state.refresh_target());
    assert!(state.tasks.latest().is_some());
    state.set_query("");
    assert_eq!(state.status, None);
    state.select(Resource::Repo);
    state.navigate(Page::Data);
    assert_eq!(state.status, None);
}
