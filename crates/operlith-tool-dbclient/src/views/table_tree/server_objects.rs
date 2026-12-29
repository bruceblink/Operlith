//! Server Objects 元数据状态、加载流程和对象树行渲染。

use std::collections::HashSet;

use gpui_kit::component::{ActiveTheme, Icon, IconName, Sizable as _, h_flex, tooltip::Tooltip};
use gpui_kit::{
    AnyElement, ClickEvent, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, relative,
};
use operlith_domain::entities::{ServerObjectGroup, contains_case_insensitive};
use operlith_domain::error::DomainError;
use tracing::warn;

use super::{TableTreePanel, row::TreeRow};

#[derive(Default)]
pub(super) struct ServerObjectsState {
    pub(super) loading: bool,
    pub(super) groups: Vec<ServerObjectGroup>,
    pub(super) error: Option<ServerObjectsError>,
    pub(super) is_expanded: bool,
    pub(super) open_groups: HashSet<String>,
    pub(super) groups_initialized: bool,
    pub(super) request_generation: u64,
}

/// 服务级对象错误只保存可显示的分类，避免驱动原始消息进入对象树。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ServerObjectsError {
    Unsupported,
    Permission,
    Failed,
}

impl ServerObjectsError {
    pub(super) fn from_domain(error: &DomainError) -> Self {
        match error {
            DomainError::NotImplemented(_) => Self::Unsupported,
            DomainError::Forbidden(_) => Self::Permission,
            DomainError::QueryFailed(message)
                if message.starts_with("权限不足")
                    || message.starts_with("目标账号没有创建或访问")
                    || message
                        .to_ascii_lowercase()
                        .starts_with("permission denied")
                    || message.to_ascii_lowercase().starts_with("access denied") =>
            {
                Self::Permission
            }
            _ => Self::Failed,
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::Unsupported => "当前驱动不支持服务级对象",
            Self::Permission => "权限不足，无法读取服务级对象",
            Self::Failed => "读取服务级对象失败",
        }
    }

    fn can_retry(self) -> bool {
        self != Self::Unsupported
    }
}

impl ServerObjectsState {
    /// 切换连接时清空旧对象，避免把上一个数据库的用户或 collation 显示到新连接。
    pub(super) fn reset_for_connection(&mut self) {
        self.loading = false;
        self.groups.clear();
        self.error = None;
        // 新连接先展示 Schema/数据库列表；Server Objects 需要用户明确展开，避免抢占默认视口。
        self.is_expanded = false;
        self.open_groups.clear();
        self.groups_initialized = false;
        self.request_generation = self.request_generation.wrapping_add(1);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ExplorerRowKind {
    Root,
    Group,
    Item,
    Retry,
    VirtualRoot,
    VirtualItem,
}

impl ExplorerRowKind {
    fn icon(self) -> IconName {
        match self {
            Self::Root => IconName::HardDrive,
            Self::Group => IconName::Folder,
            Self::Retry => IconName::ArrowRight,
            Self::Item => IconName::File,
            Self::VirtualRoot => IconName::Network,
            Self::VirtualItem => IconName::Eye,
        }
    }
}

impl TableTreePanel {
    /// 读取 Server Objects；请求代际和连接 ID 同时校验，阻止旧连接结果写回。
    pub(super) fn load_server_objects(&mut self, cx: &mut Context<Self>) {
        if self.server_objects.loading {
            return;
        }
        let Some(conn) = self.connection.clone() else {
            return;
        };
        self.server_objects.request_generation =
            self.server_objects.request_generation.wrapping_add(1);
        let request_generation = self.server_objects.request_generation;
        self.server_objects.loading = true;
        self.server_objects.error = None;
        self.invalidate_tree_rows();
        cx.notify();

        let service = self.service.clone();
        cx.spawn(async move |this, cx| {
            let result = service.list_server_objects(&conn).await;
            if let Err(error) = &result {
                warn!(
                    operation = "sql_metadata_server_objects",
                    connection_id = %conn.id,
                    driver = ?conn.driver,
                    category = ?ServerObjectsError::from_domain(error),
                    "load server objects failed"
                );
            }
            let _ = this.update(cx, |this, cx| {
                // Schema 刷新有独立代际，不能使此请求挂起。连接切换会递增本请求代际。
                let is_current = this.server_objects.request_generation == request_generation
                    && this.connection.as_ref().map(|current| &current.id) == Some(&conn.id);
                if !is_current {
                    return;
                }
                this.server_objects.loading = false;
                match result {
                    Ok(groups) => {
                        let names: HashSet<&str> =
                            groups.iter().map(|group| group.name.as_str()).collect();
                        if !this.server_objects.groups_initialized {
                            // 排序规则目录可能有几百项，先显示分组，让相邻入口留在视口内。
                            this.server_objects.open_groups = groups
                                .iter()
                                .filter(|group| group.name != "collations")
                                .map(|group| group.name.clone())
                                .collect();
                            this.server_objects.groups_initialized = true;
                        } else {
                            this.server_objects
                                .open_groups
                                .retain(|name| names.contains(name.as_str()));
                        }
                        this.server_objects.groups = groups;
                    }
                    Err(error) => {
                        this.server_objects.error = Some(ServerObjectsError::from_domain(&error));
                    }
                }
                this.invalidate_tree_rows();
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn toggle_server_objects(&mut self, cx: &mut Context<Self>) {
        self.server_objects.is_expanded = !self.server_objects.is_expanded;
        if self.server_objects.is_expanded {
            self.ensure_server_objects_loaded(cx);
        }
        self.invalidate_tree_rows();
        cx.notify();
    }

    /// 用户展开或搜索对象名时首次读取；失败后由重试操作重新发起。
    pub(super) fn ensure_server_objects_loaded(&mut self, cx: &mut Context<Self>) {
        if !self.server_objects.groups_initialized && self.server_objects.error.is_none() {
            self.load_server_objects(cx);
        }
    }

    /// 搜索需覆盖服务级对象，切换连接后也沿用当前搜索。
    pub(super) fn ensure_server_objects_for_search(&mut self, cx: &mut Context<Self>) {
        if !self.search_query.is_empty() {
            self.ensure_server_objects_loaded(cx);
        }
    }

    /// 全局刷新重新读取已访问对象，避免收起后继续使用旧缓存。
    pub(super) fn refresh_visited_server_objects(&mut self, cx: &mut Context<Self>) {
        if self.server_objects.is_expanded || self.server_objects.groups_initialized {
            self.load_server_objects(cx);
        }
    }

    pub(super) fn toggle_server_object_group(
        &mut self,
        group_name: String,
        cx: &mut Context<Self>,
    ) {
        if !self.server_objects.open_groups.insert(group_name.clone()) {
            self.server_objects.open_groups.remove(&group_name);
        }
        self.invalidate_tree_rows();
        cx.notify();
    }
}

/// 将 Server Objects 状态展开成与 schema/table 行相同的扁平树行。
pub(super) fn append_rows(rows: &mut Vec<TreeRow>, state: &ServerObjectsState, filter: &str) {
    let has_filter = !filter.is_empty();
    let root_matches = !has_filter
        || state.loading
        || state.error.is_some_and(ServerObjectsError::can_retry)
        || contains_case_insensitive("Server Objects", filter)
        || state.groups.iter().any(|group| {
            contains_case_insensitive(&group.name, filter)
                || group.items.iter().any(|item| {
                    contains_case_insensitive(&item.name, filter)
                        || item
                            .detail
                            .as_deref()
                            .is_some_and(|detail| contains_case_insensitive(detail, filter))
                })
        });
    if !root_matches {
        return;
    }

    let is_expanded = state.is_expanded || has_filter;
    rows.push(TreeRow::ServerObject {
        kind: ExplorerRowKind::Root,
        group_index: 0,
        label: "Server Objects".into(),
        detail: None,
        count: 0,
        is_expanded,
    });
    if !is_expanded {
        return;
    }
    if state.loading && state.groups.is_empty() {
        rows.push(TreeRow::SchemaPlaceholder {
            text: "加载 Server Objects…".into(),
            is_error: false,
        });
    } else if state.loading {
        rows.push(TreeRow::SchemaPlaceholder {
            text: "正在刷新 Server Objects…".into(),
            is_error: false,
        });
    }
    if let Some(error) = state.error {
        rows.push(TreeRow::SchemaPlaceholder {
            text: if state.groups_initialized {
                format!("{}，保留上次结果", error.message())
            } else {
                error.message().into()
            },
            is_error: true,
        });
        if error.can_retry() {
            rows.push(TreeRow::ServerObject {
                kind: ExplorerRowKind::Retry,
                group_index: 0,
                label: "重试 Server Objects".into(),
                detail: None,
                count: 0,
                is_expanded: false,
            });
        }
    } else if state.groups_initialized
        && !state.loading
        && state.groups.iter().all(|group| group.items.is_empty())
    {
        rows.push(TreeRow::SchemaPlaceholder {
            text: "（无服务级对象）".into(),
            is_error: false,
        });
    }

    for (group_index, group) in state.groups.iter().enumerate() {
        let group_matches = !has_filter
            || contains_case_insensitive(&group.name, filter)
            || group.items.iter().any(|item| {
                contains_case_insensitive(&item.name, filter)
                    || item
                        .detail
                        .as_deref()
                        .is_some_and(|detail| contains_case_insensitive(detail, filter))
            });
        if !group_matches {
            continue;
        }
        let group_expanded = has_filter || state.open_groups.contains(&group.name);
        rows.push(TreeRow::ServerObject {
            kind: ExplorerRowKind::Group,
            group_index,
            label: group.name.clone(),
            detail: None,
            count: group.items.len(),
            is_expanded: group_expanded,
        });
        if !group_expanded {
            continue;
        }
        for item in &group.items {
            if has_filter
                && !contains_case_insensitive(&item.name, filter)
                && !item
                    .detail
                    .as_deref()
                    .is_some_and(|detail| contains_case_insensitive(detail, filter))
            {
                continue;
            }
            rows.push(TreeRow::ServerObject {
                kind: ExplorerRowKind::Item,
                group_index,
                label: item.name.clone(),
                detail: item.detail.clone(),
                count: 0,
                is_expanded: false,
            });
        }
    }
}

/// 根据行层级生成 DataGrip 风格的紧凑对象节点；子项的二次点击复制名称。
struct ServerObjectRowSpec<'a> {
    kind: ExplorerRowKind,
    group_index: usize,
    label: &'a str,
    detail: Option<&'a str>,
    count: usize,
    is_expanded: bool,
}

struct ServerObjectRowPalette {
    muted_fg: gpui_kit::Hsla,
    fg: gpui_kit::Hsla,
}

fn render_object_detail(value: &str, selector: String, color: gpui_kit::Hsla) -> impl IntoElement {
    div()
        .debug_selector(move || selector.clone())
        .flex_none()
        .max_w(relative(0.45))
        .text_xs()
        .text_color(color)
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(format!("· {value}"))
}

fn render_row(
    panel: &TableTreePanel,
    spec: ServerObjectRowSpec<'_>,
    palette: ServerObjectRowPalette,
    cx: &mut Context<TableTreePanel>,
) -> AnyElement {
    let ServerObjectRowSpec {
        kind,
        group_index,
        label,
        detail,
        count,
        is_expanded,
    } = spec;
    let ServerObjectRowPalette { muted_fg, fg } = palette;
    let row_height = operlith_ui::content_density(cx).row_height(28.0, 24.0);
    let chevron = if is_expanded {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    };
    let indent = match kind {
        ExplorerRowKind::Root | ExplorerRowKind::VirtualRoot => 8.0,
        ExplorerRowKind::Group | ExplorerRowKind::Retry => 28.0,
        ExplorerRowKind::Item | ExplorerRowKind::VirtualItem => 48.0,
    };
    let icon = kind.icon();
    let row_id = format!("server-object-{:?}-{}-{}", kind, group_index, label);
    let row_selector = if kind == ExplorerRowKind::Retry {
        "server-object-retry".into()
    } else {
        format!("server-object-row-{:?}-{}-{}", kind, group_index, label)
    };
    let label_selector = format!("server-object-label-{:?}-{}-{}", kind, group_index, label);
    let detail_selector = format!("server-object-detail-{:?}-{}-{}", kind, group_index, label);
    let label = if count == 0 {
        label.to_string()
    } else {
        format!("{label} {count}")
    };
    let copy_value = label.clone();
    let detail = detail.map(str::to_string);
    let muted_bg = cx.theme().muted;
    let mut row =
        h_flex()
            .id(row_id)
            .debug_selector(move || row_selector.clone())
            .w_full()
            .h(px(row_height))
            .flex_none()
            .items_center()
            .gap_1()
            .pl(px(indent))
            .pr_2()
            .cursor_pointer()
            .hover(move |this| this.bg(muted_bg))
            .children(
                matches!(kind, ExplorerRowKind::Root | ExplorerRowKind::Group)
                    .then(|| Icon::new(chevron).xsmall().text_color(muted_fg)),
            )
            .child(Icon::new(icon).xsmall().text_color(muted_fg))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .gap_1()
                    .child(
                        div()
                            .debug_selector(move || label_selector.clone())
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(fg)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(label),
                    )
                    .children(detail.as_ref().map(|value| {
                        render_object_detail(value, detail_selector.clone(), muted_fg)
                    })),
            );

    match kind {
        ExplorerRowKind::Root => {
            row = row.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.toggle_server_objects(cx);
            }));
        }
        ExplorerRowKind::Group => {
            let group_name = panel
                .server_objects
                .groups
                .get(group_index)
                .map(|group| group.name.clone())
                .unwrap_or_default();
            row = row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.toggle_server_object_group(group_name.clone(), cx);
            }));
        }
        ExplorerRowKind::Retry => {
            row = row.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.load_server_objects(cx);
            }));
        }
        ExplorerRowKind::Item => {
            let tooltip = detail.map_or_else(
                || copy_value.clone(),
                |detail| format!("{copy_value}\n{detail}"),
            );
            row = row
                .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
                .on_click(cx.listener(move |_, event: &ClickEvent, window, cx| {
                    if operlith_ui::has_primary_modifier(event)
                        && operlith_ui::is_primary_modifier_double_click(event)
                    {
                        operlith_ui::copy_text_with_notification(copy_value.clone(), window, cx);
                    }
                }));
        }
        ExplorerRowKind::VirtualRoot | ExplorerRowKind::VirtualItem => {
            unreachable!("virtual rows use the virtual view renderer");
        }
    }
    row.into_any_element()
}

pub(super) fn render_tree_row(
    panel: &TableTreePanel,
    row: &TreeRow,
    muted_fg: gpui_kit::Hsla,
    fg: gpui_kit::Hsla,
    cx: &mut Context<TableTreePanel>,
) -> AnyElement {
    let TreeRow::ServerObject {
        kind,
        group_index,
        label,
        detail,
        count,
        is_expanded,
        ..
    } = row
    else {
        unreachable!("server object renderer received another row kind");
    };
    render_row(
        panel,
        ServerObjectRowSpec {
            kind: *kind,
            group_index: *group_index,
            label,
            detail: detail.as_deref(),
            count: *count,
            is_expanded: *is_expanded,
        },
        ServerObjectRowPalette { muted_fg, fg },
        cx,
    )
}
