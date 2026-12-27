use super::{
    FileOp, HISTORY_PAGE_SIZE, file_operation_completed, history_page_has_more, next_history_skip,
};

#[test]
fn file_operation_feedback_identifies_the_selected_resources() {
    assert_eq!(
        file_operation_completed(FileOp::Stage, &["src/main.rs".into()]),
        "已暂存 src/main.rs"
    );
    assert_eq!(
        file_operation_completed(FileOp::Unstage, &["a".into(), "b".into()]),
        "已取消暂存 2 个文件"
    );
    assert_eq!(
        file_operation_completed(FileOp::Discard, &["a".into()]),
        "已丢弃 a 的改动"
    );
}

#[test]
fn file_operation_feedback_keeps_long_path_target_readable() {
    let path = format!("src/{}/module/长路径.txt", "目录".repeat(100));
    assert_eq!(
        file_operation_completed(FileOp::Stage, &[path]),
        "已暂存 …/module/长路径.txt"
    );
}

#[test]
fn next_skip_uses_returned_page_position_not_retained_row_count() {
    assert_eq!(next_history_skip(1_000, 1_000), 2_000);
    assert_eq!(next_history_skip(usize::MAX, 1), usize::MAX);
}

#[test]
fn duplicate_only_page_stops_without_claiming_the_cache_limit() {
    assert!(!history_page_has_more(HISTORY_PAGE_SIZE, 0, false));
    assert!(history_page_has_more(HISTORY_PAGE_SIZE, 1, false));
    assert!(!history_page_has_more(HISTORY_PAGE_SIZE, 1, true));
}
