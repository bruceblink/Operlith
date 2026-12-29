use super::*;

pub(super) fn platform_button(
    platform: ContainerPlatform,
    selected: ContainerPlatform,
    cx: &mut Context<ContainerView>,
) -> AnyElement {
    let id = match platform {
        ContainerPlatform::Docker => "container-platform-docker",
        ContainerPlatform::Kubernetes => "container-platform-kubernetes",
    };
    operlith_ui::clickable_button(id)
        .debug_selector(move || id.into())
        .ghost()
        .small()
        .icon(if platform == ContainerPlatform::Docker {
            IconName::HardDrive
        } else {
            IconName::Network
        })
        .label(platform.label())
        .selected(platform == selected)
        .on_click(
            cx.listener(move |this, _: &ClickEvent, _, cx| this.select_platform(platform, cx)),
        )
        .into_any_element()
}

pub(super) fn resource_table_row(
    kind: &'static str,
    columns: &'static [ResourceTableColumn],
    row: ResourceTableRow,
    row_index: usize,
    interaction: (Option<&str>, bool),
    theme: &gpui_kit::component::theme::Theme,
    cx: &mut Context<ContainerView>,
) -> TableRow {
    let (selected_id, can_read) = interaction;
    let palette = operlith_ui::pulse_ui::pulse_palette(cx);
    debug_assert_eq!(
        row.cells.len(),
        columns.len(),
        "resource table row must match its column definition"
    );
    let detail_id = row.id.clone();
    let row_id = format!("container-resource-{kind}-{}", row.id);
    let row_selector = row_id.clone();
    let selected = selected_id == Some(row.id.as_str());
    let zebra = palette.raised.opacity(0.45);
    TableRow::new(SharedString::from(row_id.clone()), row_index + 2)
        .w_full()
        .flex()
        .h_7()
        .flex_none()
        .when(!selected && row_index.is_multiple_of(2), |row| {
            row.bg(zebra)
        })
        .when(selected, |row| row.bg(palette.selected))
        .debug_selector(move || row_selector.clone())
        .children(row.cells.into_iter().zip(columns.iter()).enumerate().map(
            |(index, (value, column))| {
                let cell_id = format!("{row_id}-cell-{}", column.key);
                let cell_selector = cell_id.clone();
                let text_selector = format!("{cell_id}-text");
                TableCell::new(SharedString::from(cell_id.clone()), index + 1)
                    .accessibility_id(cell_id)
                    .aria_label(format!("{}：{value}", column.label))
                    .w(px(column.width))
                    .flex_none()
                    .when(index == 0, |cell| cell.flex_grow(1.0))
                    .px_2()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .debug_selector(move || cell_selector.clone())
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .when(index == 0 || column.key == "image", |cell| {
                                cell.text_ellipsis_middle()
                            })
                            .text_color(theme.foreground)
                            .when(matches!(column.key, "id" | "size" | "containers"), |cell| {
                                cell.font_family(theme.mono_font_family.clone())
                            })
                            .debug_selector(move || text_selector.clone())
                            .child(value),
                    )
            },
        ))
        .when(can_read, |row| {
            row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.load_detail(detail_id.clone(), cx);
            }))
        })
}

/// Sort the currently loaded rows with typed keys so numeric fields never use
/// formatted labels and unavailable values stay at the bottom in both directions.
pub(super) fn sort_resource_rows(
    mut rows: Vec<ResourceTableRow>,
    columns: &[ResourceTableColumn],
    sort: Option<ResourceSortState>,
) -> Vec<ResourceTableRow> {
    let Some(sort) = sort else {
        return rows;
    };
    let Some(column_index) = columns.iter().position(|column| column.key == sort.column) else {
        return rows;
    };

    rows.sort_by(|left, right| {
        let left = left
            .sort_values
            .get(column_index)
            .unwrap_or(&ResourceSortValue::Missing);
        let right = right
            .sort_values
            .get(column_index)
            .unwrap_or(&ResourceSortValue::Missing);
        compare_resource_sort_values(left, right, sort.ascending)
    });
    rows
}

pub(super) fn next_resource_sort_state(
    current: Option<ResourceSortState>,
    column: &'static str,
) -> ResourceSortState {
    match current.filter(|sort| sort.column == column) {
        Some(sort) => ResourceSortState {
            column,
            ascending: !sort.ascending,
        },
        None => ResourceSortState {
            column,
            ascending: true,
        },
    }
}

pub(super) fn compare_resource_sort_values(
    left: &ResourceSortValue,
    right: &ResourceSortValue,
    ascending: bool,
) -> std::cmp::Ordering {
    use std::cmp::Ordering;

    match (left, right) {
        (ResourceSortValue::Missing, ResourceSortValue::Missing) => Ordering::Equal,
        (ResourceSortValue::Missing, _) => Ordering::Greater,
        (_, ResourceSortValue::Missing) => Ordering::Less,
        (ResourceSortValue::Text(left), ResourceSortValue::Text(right)) => {
            compare_for_direction(left.cmp(right), ascending)
        }
        (ResourceSortValue::Number(left), ResourceSortValue::Number(right)) => {
            compare_for_direction(left.cmp(right), ascending)
        }
        (ResourceSortValue::Text(_), ResourceSortValue::Number(_)) => {
            compare_for_direction(Ordering::Less, ascending)
        }
        (ResourceSortValue::Number(_), ResourceSortValue::Text(_)) => {
            compare_for_direction(Ordering::Greater, ascending)
        }
    }
}

pub(super) fn compare_for_direction(
    ordering: std::cmp::Ordering,
    ascending: bool,
) -> std::cmp::Ordering {
    if ascending {
        ordering
    } else {
        ordering.reverse()
    }
}

pub(super) fn resource_value(value: Option<&str>) -> String {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map_or_else(|| "—".into(), str::to_owned)
}

pub(super) fn format_resource_values<'a>(values: impl IntoIterator<Item = &'a str>) -> String {
    let values = values
        .into_iter()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>();
    if values.is_empty() {
        "—".into()
    } else {
        values.join(", ")
    }
}

pub(super) fn format_container_ports(ports: &[DockerContainerPort]) -> String {
    let mappings = ports
        .iter()
        .filter_map(|port| {
            let protocol = port
                .protocol
                .as_deref()
                .filter(|protocol| !protocol.is_empty())
                .unwrap_or("tcp");
            match (port.public_port, port.private_port) {
                (Some(public), Some(private)) => {
                    let host = port
                        .ip
                        .as_deref()
                        .filter(|ip| !ip.is_empty() && *ip != "0.0.0.0")
                        .map_or_else(|| public.to_string(), |ip| format!("{ip}:{public}"));
                    Some(format!("{host} → {private}/{protocol}"))
                }
                (Some(public), None) => Some(format!("{public}/{protocol}")),
                (None, Some(private)) => Some(format!("{private}/{protocol}")),
                (None, None) => None,
            }
        })
        .collect::<Vec<_>>();
    if mappings.is_empty() {
        "—".into()
    } else {
        mappings.join(", ")
    }
}

pub(super) fn format_image_platform(os: Option<&str>, architecture: Option<&str>) -> String {
    match (os.map(str::trim), architecture.map(str::trim)) {
        (Some(os), Some(architecture)) if !os.is_empty() && !architecture.is_empty() => {
            format!("{os}/{architecture}")
        }
        (Some(os), _) if !os.is_empty() => os.into(),
        (_, Some(architecture)) if !architecture.is_empty() => architecture.into(),
        _ => "—".into(),
    }
}

pub(super) fn short_resource_id(id: &str) -> String {
    id.strip_prefix("sha256:")
        .unwrap_or(id)
        .chars()
        .take(12)
        .collect()
}
