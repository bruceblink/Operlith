//! 通过真实 GPUI 控件验证目录、差异、详情和标签之间的状态。

use super::*;
use crate::develop::{File, Scope};

fn selected(view: &Entity<Workbench>, visual: &mut VisualTestContext) -> Option<File> {
    view.read_with(visual, |view, _| view.develop.selected())
}

#[gpui_kit::test]
fn develop_scopes_files_and_inspector_follow_the_selected_repository(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    for (width, height) in [(1008.0, 672.0), (1024.0, 768.0), (1440.0, 900.0)] {
        visual.simulate_resize(size(px(width), px(height)));
        visual.run_until_parked();
        click(visual, "home-nav-develop");
        for selector in [
            "home-resource-entry-repo",
            "home-develop-scope-src",
            "home-develop-scope-migrations",
            "home-develop-scope-tests",
            "home-develop-review",
            "home-develop-wrap",
            "home-develop-files",
            "home-develop-diff-file",
            "home-develop-inspector-file",
        ] {
            assert_in_window(visual, selector, width, height);
        }
        let files_width = bounds(visual, "home-develop-files").size.width;
        assert!(files_width >= px(142.0) && files_width <= px(205.0));
        if width == 1008.0 {
            assert!(files_width <= px(150.0));
        } else if width == 1440.0 {
            assert!(files_width >= px(200.0));
        }
        assert!(
            bounds(visual, "home-develop-review").top()
                <= bounds(visual, "home-page-heading").top()
        );
        click(visual, "home-resource-entry-repo");
        assert_eq!(selected(&workbench, visual), Some(File::Service));
        click(visual, "home-develop-file-config");
        assert_eq!(selected(&workbench, visual), Some(File::Config));
        click(visual, "home-develop-scope-src");
        assert_eq!(selected(&workbench, visual), Some(File::Config));
        click(visual, "home-develop-scope-tests");
        assert_eq!(selected(&workbench, visual), Some(File::Tests));
        assert!(visual.debug_bounds("home-develop-file-config").is_none());
        assert!(visual.debug_bounds("home-develop-inspector-file").is_some());
        click(visual, "home-develop-scope-migrations");
        assert_eq!(selected(&workbench, visual), None);
        assert!(visual.debug_bounds("home-develop-empty-files").is_some());
        assert!(visual.debug_bounds("home-develop-inspector-file").is_none());
        assert_eq!(disabled(visual, "home-develop-review"), Some(true));
        click(visual, "home-resource-entry-repo");
        assert_eq!(selected(&workbench, visual), Some(File::Tests));
        assert!(visual.debug_bounds("home-develop-review").is_some());
        assert!(!disabled(visual, "home-develop-review").unwrap_or(false));
        click(visual, "home-develop-file-service");
    }
}

#[gpui_kit::test]
fn develop_wrap_review_and_selection_survive_resource_switches(cx: &mut TestAppContext) {
    let (workbench, visual) = open_home(cx);
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    visual.run_until_parked();
    click(visual, "home-nav-develop");
    let unwrapped = bounds(visual, "home-develop-long-line").size.height;
    click(visual, "home-develop-wrap");
    assert!(workbench.read_with(visual, |view, _| view.develop.wrap));
    assert!(bounds(visual, "home-develop-long-line").size.height > unwrapped);
    click(visual, "home-develop-review");
    assert!(
        visual
            .debug_bounds("home-develop-review-feedback")
            .is_some()
    );
    assert_eq!(
        workbench.read_with(visual, |view, _| view.develop.reviewed),
        Some(File::Service)
    );
    click(visual, "home-develop-file-preview");
    assert!(
        visual
            .debug_bounds("home-develop-review-feedback")
            .is_none()
    );
    click(visual, "home-nav-data");
    click(visual, "home-tab-repo");
    assert_eq!(selected(&workbench, visual), Some(File::Preview));
    assert_eq!(
        workbench.read_with(visual, |view, _| view.develop.scope),
        Scope::Root
    );
    assert!(workbench.read_with(visual, |view, _| view.develop.wrap));
    click(visual, "home-develop-wrap");
    assert!(!workbench.read_with(visual, |view, _| view.develop.wrap));
}
