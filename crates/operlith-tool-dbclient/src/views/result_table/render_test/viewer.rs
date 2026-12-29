use super::*;
use crate::views::result_panel::SortDir;
use crate::views::result_table::RowFilter;

/// The value viewer should stay inside supported window widths and remain closable as a dialog.
#[gpui_kit::test]
fn selected_cell_value_viewer_stays_inside_three_window_widths(cx: &mut TestAppContext) {
    cx.update(gpui_kit::component::init);
    let full_value = serde_json::json!({
        "text": "长".repeat(96_000),
        "nested": [null, {"row": 101}],
        "tail": "complete-value",
    });
    let result = Arc::new(QueryResult {
        columns: vec!["id".into(), "payload".into()],
        column_types: vec!["INT".into(), "JSON".into()],
        rows: vec![
            Row {
                values: vec![Value::Int(101), Value::Json(full_value.clone())],
            },
            Row {
                values: vec![Value::Int(102), Value::Null],
            },
        ],
        affected_rows: 0,
        elapsed_ms: 1,
        warnings: Vec::new(),
        truncated: false,
    });
    let sort = Some((0, SortDir::Desc));
    let display_view = build_display_view(&result, sort, "", "");
    let display_view_key = DisplayViewCacheKey {
        result_identity: Arc::as_ptr(&result) as usize,
        result_revision: 0,
        sort_by: sort,
        column_filter: String::new(),
        row_filter: RowFilter::Text(String::new()),
        display_binary_16_as_uuid: true,
    };
    let mut panel_entity = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(|cx| {
            let mut panel = ResultPanel::new(window, cx);
            panel.state = ResultState::Ok(result.clone());
            panel.selected_cell = Some((0, 1));
            panel.sort_by = sort;
            panel.pagination = Some(ResultPagination {
                page: 1,
                page_size: 100,
                has_more: true,
                total: TotalRows::Known(205),
            });
            panel.display_view_cache = Some(DisplayViewCache {
                key: display_view_key,
                view: display_view,
            });
            panel
        });
        panel_entity = Some(panel.clone());
        let host = cx.new(|_| ResultDialogTestHost {
            panel: panel.clone(),
        });
        gpui_kit::component::Root::new(host, window, cx)
    });
    let panel = panel_entity.expect("result panel should be initialized");
    cx.run_until_parked();

    for width in [360.0, 1024.0, 1440.0] {
        cx.simulate_resize(size(px(width), px(620.0)));
        panel.update_in(cx, |panel, window, cx| {
            let view = cached_display_view(panel, &result, cx).unwrap();
            assert_eq!(
                panel.result_row_location(0, &view.display_indices),
                (102, true)
            );
            assert_eq!(panel.result_row_location(0, &[1]), (101, false));
            if width == 360.0 {
                super::super::helpers::open_cell_editor(panel, 0, 1, window, cx);
            } else {
                panel.open_selected_cell_viewer(window, cx);
            }
        });
        cx.run_until_parked();

        let viewer = cx
            .debug_bounds("result-value-viewer")
            .expect("selected cell should open the value viewer");
        let scroll_area = cx
            .debug_bounds("result-value-viewer-scroll-area")
            .expect("value viewer should render a scroll area");
        assert!(viewer.size.width > px(0.0), "查看器不能被压缩为零宽");
        assert!(
            viewer.right() <= px(width),
            "查看器不能越出窗口：viewer={viewer:?}, width={width}"
        );
        assert!(
            scroll_area.right() <= viewer.right(),
            "滚动区域不能越出查看器：scroll_area={scroll_area:?}, viewer={viewer:?}"
        );
        assert!(
            cx.debug_bounds("result-value-viewer-content-frame")
                .is_some(),
            "value viewer should render a selectable bounded content area"
        );
        assert!(
            cx.debug_bounds("result-value-viewer-meta").is_some(),
            "value viewer should expose column type and value state metadata"
        );
        assert!(
            cx.debug_bounds("result-value-viewer-copy-toolbar")
                .is_some(),
            "value viewer should expose copy format actions"
        );
        assert!(
            cx.debug_bounds("result-value-viewer-h-scrollbar").is_some(),
            "value viewer should provide horizontal scrolling for long lines"
        );
        assert!(
            cx.debug_bounds("result-value-viewer-preview-limit")
                .is_some()
        );
        if width == 360.0 {
            assert!(cx.debug_bounds("result-value-viewer-read-only").is_some());
            let copy = cx.debug_bounds("result-value-copy-Json").unwrap();
            cx.simulate_click(copy.center(), Modifiers::default());
            cx.run_until_parked();
            let copied = cx.read_from_clipboard().unwrap().text().unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&copied).unwrap(),
                full_value
            );
        }

        let close = cx
            .debug_bounds("result-value-viewer-close-button")
            .expect("value viewer should expose a close button");
        assert!(
            close.right() <= px(width),
            "关闭操作不能越出窗口：close={close:?}, width={width}"
        );
        cx.simulate_click(close.center(), Modifiers::default());
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("result-value-viewer").is_none(),
            "closing the value viewer should remove the dialog"
        );
    }
}
