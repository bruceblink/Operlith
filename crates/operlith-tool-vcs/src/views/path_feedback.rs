use super::inline_text_preview;

const PATH_LABEL_LIMIT: usize = 80;

/// 保留长路径的文件名和最近的父目录，供短提示显示。
pub(super) fn feedback_path(path: &str) -> String {
    let path = inline_text_preview(path, usize::MAX);
    if path.chars().count() <= PATH_LABEL_LIMIT {
        return path;
    }
    let (parent, file) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
    let parent = parent.rsplit('/').next().unwrap_or_default();
    let with_parent = format!("…/{parent}/{file}");
    if !parent.is_empty() && with_parent.chars().count() <= PATH_LABEL_LIMIT {
        return with_parent;
    }
    let file: String = file
        .chars()
        .rev()
        .take(PATH_LABEL_LIMIT - 2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("…/{file}")
}

/// 仅缩短已知 Git 操作错误的路径。错误原文仍由复制按钮提供。
pub(super) fn compact_operation_error(error: &str) -> String {
    const ACTIONS: &[&str] = &[
        "暂存失败：",
        "取消暂存失败：",
        "丢弃改动失败：",
        "改动片段暂存失败：",
        "撤回 hunk 到工作区失败：",
        "回滚 hunk 到 index 失败：",
        "回滚 hunk 失败：",
    ];
    for (index, _) in error.match_indices(" 的") {
        let suffix = &error[index + " 的".len()..];
        if ACTIONS.iter().any(|action| suffix.starts_with(action)) {
            return format!("{}{}", feedback_path(&error[..index]), &error[index..]);
        }
    }
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::{compact_operation_error, feedback_path};

    #[test]
    fn long_path_keeps_the_file_and_nearest_parent() {
        let path = format!("src/{}/module/长路径.txt", "目录".repeat(100));
        assert_eq!(feedback_path(&path), "…/module/长路径.txt");
        assert_eq!(feedback_path("src/main.rs"), "src/main.rs");
    }

    #[test]
    fn long_file_name_is_bounded_and_keeps_the_extension() {
        let path = format!("src/{}.txt", "文".repeat(150));
        let label = feedback_path(&path);
        assert!(label.chars().count() <= 80);
        assert!(label.ends_with(".txt"));
    }

    #[test]
    fn error_display_keeps_the_reason_and_leaves_the_original_for_copying() {
        let path = format!("src/{}/module/长路径.txt", "目录".repeat(100));
        let original = format!("{path} 的改动片段暂存失败：权限不足");
        assert_eq!(
            compact_operation_error(&original),
            "…/module/长路径.txt 的改动片段暂存失败：权限不足"
        );
        assert!(original.starts_with(&path));
        assert_eq!(compact_operation_error("连接失败"), "连接失败");
    }
}
