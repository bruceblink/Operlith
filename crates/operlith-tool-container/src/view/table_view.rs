use super::*;

impl ContainerView {
    pub(super) fn render_resource_list(
        &self,
        kind: &'static str,
        columns: &'static [ResourceTableColumn],
        rows: Vec<ResourceTableRow>,
        empty: &'static str,
        presentation: (&gpui_kit::component::theme::Theme, bool),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (theme, compact) = presentation;
        let sort = self.resource_sorts.get(kind).copied();
        let rows = if self.service.is_none() {
            sort_resource_rows(rows, columns, sort)
        } else {
            rows
        };
        let resource_count = rows.len();
        let pagination = self.render_resource_pagination(cx);
        let body = self.render_resource_table_body(kind, columns, rows, empty, theme, cx);
        let detail = self.render_detail(theme, compact, cx);
        let short_list_with_detail = detail.is_some() && (1..=4).contains(&resource_count);
        // The table and details share the available height. Each owns its scroll
        // viewport, keeping selection and actions visible without page scrolling.
        v_flex()
            .id("container-resource-panel")
            .debug_selector(|| "container-resource-panel".into())
            .w_full()
            .min_w_0()
            .flex_1()
            .min_h_0()
            .gap(if compact { px(6.0) } else { px(12.0) })
            .child(
                operlith_ui::pulse_ui::pulse_panel(cx)
                    .flex_1()
                    .flex_grow(1.4)
                    .min_w_0()
                    .min_h_0()
                    .when(compact, |panel| panel.p(px(6.0)))
                    .when(short_list_with_detail, |panel| {
                        // Space for the header, rendered rows, scrollbar and panel padding.
                        panel.max_h(rems(1.75 * (resource_count + 1) as f32 + 2.75))
                    })
                    .overflow_hidden()
                    .child(body),
            )
            .when_some(pagination, |panel, pagination| panel.child(pagination))
            .when_some(detail, |panel, detail| panel.child(detail))
            .into_any_element()
    }

    fn render_resource_table_body(
        &self,
        kind: &'static str,
        columns: &'static [ResourceTableColumn],
        rows: Vec<ResourceTableRow>,
        empty: &'static str,
        theme: &gpui_kit::component::theme::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let resource_count = rows.len();
        let kind_label = match kind {
            "container" => "容器",
            "image" => "镜像",
            "network" => "网络",
            "volume" => "数据卷",
            _ => "资源",
        };
        if rows.is_empty() {
            div()
                .flex_1()
                .min_h_0()
                .child(empty_state(self.resource_empty_label(empty), cx))
                .into_any_element()
        } else {
            let total_width = columns.iter().map(|column| column.width).sum::<f32>();
            let selected_id = self.selected_resource_id(kind);
            let header = self.render_resource_table_header(kind, columns, theme, cx);
            let table_id = format!("container-resource-table-{kind}");
            let table = rows.into_iter().enumerate().fold(
                Table::new(SharedString::from(table_id.clone()))
                    .row_count(resource_count + 1)
                    .column_count(columns.len())
                    .accessibility_label(format!("{kind_label}资源列表，共 {} 行", resource_count))
                    .w_full()
                    .min_w(px(total_width))
                    .flex()
                    .flex_col()
                    .debug_selector(move || table_id.clone())
                    .child(header),
                |table, (index, row)| {
                    table.child(resource_table_row(
                        kind,
                        columns,
                        row,
                        index,
                        (selected_id, self.can_read_snapshot_detail()),
                        theme,
                        cx,
                    ))
                },
            );
            v_flex()
                .id("container-resource-table-frame")
                .debug_selector(|| "container-resource-table-frame".into())
                .w_full()
                .min_w_0()
                .flex_1()
                .min_h_0()
                .gap(px(4.0))
                .child(
                    div()
                        .id("container-resource-table-vertical-scroll")
                        .debug_selector(|| "container-resource-table-vertical-scroll".into())
                        .size_full()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .overflow_scroll()
                        .track_scroll(&self.resource_table_scroll)
                        .child(
                            div()
                                .id("container-resource-table-scroll")
                                .debug_selector(|| "container-resource-table-scroll".into())
                                .w_full()
                                .min_w(px(total_width))
                                .child(table),
                        ),
                )
                .child(Scrollbar::vertical(&self.resource_table_scroll).mode(ScrollbarMode::Always))
                .child(
                    Scrollbar::horizontal(&self.resource_table_scroll).mode(ScrollbarMode::Always),
                )
                .into_any_element()
        }
    }

    fn render_resource_table_header(
        &self,
        kind: &'static str,
        columns: &'static [ResourceTableColumn],
        theme: &gpui_kit::component::theme::Theme,
        cx: &mut Context<Self>,
    ) -> TableRow {
        let palette = operlith_ui::pulse_ui::pulse_palette(cx);
        let sort = self.resource_sorts.get(kind).copied();
        let header_id = format!("container-resource-{kind}-header");
        TableRow::new(SharedString::from(header_id.clone()), 1)
            .w_full()
            .flex()
            .h_7()
            .flex_none()
            .bg(palette.surface)
            .debug_selector(move || header_id.clone())
            .children(columns.iter().enumerate().map(|(index, column)| {
                let cell_id = format!("container-resource-{kind}-header-{}", column.key);
                let cell_selector = cell_id.clone();
                let column_key = column.key;
                let active_sort = sort.filter(|sort| sort.column == column_key);
                let (direction, sort_description) = match active_sort {
                    Some(sort) if sort.ascending => (
                        Some(operlith_ui::SortDirection::Ascending),
                        format!("{}，当前升序，点击切换为降序", column.label),
                    ),
                    Some(_) => (
                        Some(operlith_ui::SortDirection::Descending),
                        format!("{}，当前降序，点击切换为升序", column.label),
                    ),
                    None => (None, format!("{}，点击按此列排序", column.label)),
                };
                TableCell::new(SharedString::from(cell_id.clone()), index + 1)
                    .accessibility_id(cell_id)
                    .role(Role::ColumnHeader)
                    .aria_label(column.label)
                    .w(px(column.width))
                    .flex_none()
                    .when(index == 0, |cell| cell.flex_grow(1.0))
                    .px_2()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .debug_selector(move || cell_selector.clone())
                    .child(
                        h_flex()
                            .id(format!("container-resource-{kind}-sort-{column_key}"))
                            .debug_selector(move || {
                                format!("container-resource-{kind}-sort-{column_key}")
                            })
                            .role(Role::Button)
                            .aria_label(sort_description)
                            .w_full()
                            .min_w_0()
                            .items_center()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.toggle_resource_sort(kind, column_key, cx);
                            }))
                            .child(operlith_ui::sortable_header_content(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(column.label),
                                direction,
                                theme.muted_foreground,
                                theme.foreground,
                            )),
                    )
            }))
    }

    pub(super) fn selected_resource_id(&self, kind: &str) -> Option<&str> {
        match (kind, self.selected_detail.as_ref()) {
            ("container", Some(SelectedDetail::Container(detail))) => {
                Some(detail.summary.id.as_str())
            }
            ("image", Some(SelectedDetail::Image(detail))) => Some(detail.summary.id.as_str()),
            ("network", Some(SelectedDetail::Network(detail))) => Some(detail.summary.id.as_str()),
            ("volume", Some(SelectedDetail::Volume(detail))) => Some(detail.summary.name.as_str()),
            _ => None,
        }
    }
}
