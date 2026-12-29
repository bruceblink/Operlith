use super::*;

pub(super) fn registry_repository_row(
    repository: &ContainerRegistryRepository,
    view: &ContainerView,
    cx: &mut Context<ContainerView>,
) -> AnyElement {
    let theme = cx.theme();
    let name = repository.name.clone();
    let selector = format!("container-registry-repository-{name}");
    let selected = view.selected_registry_repository.as_deref() == Some(name.as_str());
    operlith_ui::clickable_button(format!("container-registry-repository-{name}"))
        .debug_selector(move || selector.clone())
        .ghost()
        .w_full()
        .selected(selected)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.load_registry_tags(name.clone(), cx);
        }))
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap(px(10.0))
                .child(
                    Icon::new(IconName::File)
                        .small()
                        .text_color(theme.muted_foreground),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .child(repository.name.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("读取 Tag"),
                ),
        )
        .into_any_element()
}

pub(super) fn info_panel(
    title: &'static str,
    text: String,
    cx: &gpui_kit::App,
) -> impl IntoElement {
    operlith_ui::pulse_ui::pulse_panel(cx)
        .gap(px(8.0))
        .child(operlith_ui::pulse_ui::pulse_display_heading(
            title, 16.0, cx,
        ))
        .child(
            div()
                .text_sm()
                .text_color(cx.theme().foreground)
                .child(text),
        )
}

pub(super) fn detail_info_section(
    title: &'static str,
    text: String,
    cx: &gpui_kit::App,
) -> impl IntoElement {
    v_flex()
        .w_full()
        .min_w_0()
        .gap(px(6.0))
        .child(operlith_ui::pulse_ui::pulse_display_heading(
            title, 16.0, cx,
        ))
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_sm()
                .text_color(cx.theme().foreground)
                .child(text),
        )
}

pub(super) fn empty_state(text: &'static str, cx: &gpui_kit::App) -> impl IntoElement {
    operlith_ui::pulse_ui::pulse_panel(cx)
        .id("container-empty-state")
        .debug_selector(|| "container-empty-state".into())
        .min_h(px(180.0))
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .p(px(28.0))
        .text_center()
        .child(
            Icon::new(IconName::HardDrive)
                .large()
                .text_color(operlith_ui::pulse_ui::pulse_palette(cx).muted),
        )
        .child(
            div()
                .text_sm()
                .text_color(operlith_ui::pulse_ui::pulse_palette(cx).muted)
                .child(text),
        )
}

pub(super) fn optional_number(value: Option<usize>) -> String {
    value.map_or_else(|| "未知".into(), |value| value.to_string())
}

pub(super) fn format_capacity_bytes(value: Option<u64>) -> String {
    let Some(value) = value else {
        return "未知".into();
    };
    if value >= 1024 * 1024 * 1024 {
        format!("{:.1} GiB", value as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if value >= 1024 * 1024 {
        format!("{:.1} MiB", value as f64 / (1024.0 * 1024.0))
    } else if value >= 1024 {
        format!("{:.1} KiB", value as f64 / 1024.0)
    } else {
        format!("{} B", value)
    }
}

pub(super) fn format_percent(value: Option<f64>) -> String {
    value.map_or_else(|| "未知".into(), |value| format!("{value:.1}%"))
}

pub(super) fn container_stats_text(stats: &DockerContainerStats) -> String {
    format!(
        "容器 {}\n采样时间：{}\nCPU 使用率：{}\n内存：{} / {}（{}）\n网络接收：{}\n网络发送：{}",
        stats.container_id,
        stats.read_at.as_deref().unwrap_or("未知"),
        format_percent(stats.cpu_percent),
        format_capacity_bytes(stats.memory_usage_bytes),
        format_capacity_bytes(stats.memory_limit_bytes),
        format_percent(stats.memory_percent),
        format_capacity_bytes(stats.network_rx_bytes),
        format_capacity_bytes(stats.network_tx_bytes)
    )
}

pub(super) fn container_stats_history_text(history: &VecDeque<DockerContainerStats>) -> String {
    let mut text = format!("最近 {} 次成功刷新", history.len());
    for (index, stats) in history.iter().rev().enumerate() {
        text.push_str(&format!(
            "\n{} · {} · CPU {} · 内存 {} / {} · 网络接收 {} · 网络发送 {}",
            index + 1,
            stats.read_at.as_deref().unwrap_or("未知时间"),
            format_percent(stats.cpu_percent),
            format_capacity_bytes(stats.memory_usage_bytes),
            format_capacity_bytes(stats.memory_limit_bytes),
            format_capacity_bytes(stats.network_rx_bytes),
            format_capacity_bytes(stats.network_tx_bytes)
        ));
    }
    text
}

pub(super) fn render_container_stats_trend(
    history: &VecDeque<DockerContainerStats>,
    theme: &gpui_kit::component::theme::Theme,
) -> AnyElement {
    let cpu_values = history
        .iter()
        .map(|stats| stats.cpu_percent)
        .collect::<Vec<_>>();
    let memory_values = history
        .iter()
        .map(|stats| stats.memory_percent)
        .collect::<Vec<_>>();
    v_flex()
        .id("container-detail-stats-trend-panel")
        .debug_selector(|| "container-detail-stats-trend-panel".into())
        .w_full()
        .gap(px(8.0))
        .p(px(14.0))
        .border_1()
        .border_color(theme.border)
        .rounded(px(6.0))
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("指标趋势（最早 → 最新）"),
        )
        .child(render_stats_trend_row(
            "CPU",
            "container-detail-stats-cpu-trend",
            &cpu_values,
            theme,
            false,
        ))
        .child(render_stats_trend_row(
            "内存",
            "container-detail-stats-memory-trend",
            &memory_values,
            theme,
            true,
        ))
        .into_any_element()
}

pub(super) fn render_stats_trend_row(
    label: &'static str,
    selector: &'static str,
    values: &[Option<f64>],
    theme: &gpui_kit::component::theme::Theme,
    success_color: bool,
) -> AnyElement {
    let color = if success_color {
        theme.success
    } else {
        theme.accent
    };
    let bars = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let bar_color = value.map_or(theme.muted_foreground, |_| color);
            let height = stats_trend_bar_height(*value);
            div()
                .id(format!("{selector}-bar-{index}"))
                .debug_selector(move || format!("{selector}-bar-{index}"))
                .flex_1()
                .min_w(px(4.0))
                .h(px(48.0))
                .items_end()
                .child(div().w_full().h(px(height)).rounded(px(2.0)).bg(bar_color))
                .into_any_element()
        })
        .collect::<Vec<_>>();
    h_flex()
        .id(selector)
        .debug_selector(|| selector.into())
        .w_full()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .w(px(36.0))
                .flex_none()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .h(px(48.0))
                .items_end()
                .gap(px(3.0))
                .children(bars),
        )
        .into_any_element()
}

pub(super) fn stats_trend_bar_height(value: Option<f64>) -> f32 {
    value.map_or(4.0, |value| {
        4.0 + (value.clamp(0.0, 100.0) as f32 / 100.0) * 44.0
    })
}
