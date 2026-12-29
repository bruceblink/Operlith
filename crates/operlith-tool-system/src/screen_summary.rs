use crate::{
    screen_charts::{history_chart, segmented_meter},
    screen_data::{self as data, Channel},
    screen_pages::{chart, series},
    screen_style::{accent, heading, palette, section},
    workspace::Data,
};
use gpui_kit::component::{
    ActiveTheme, Sizable,
    button::{Button, ButtonVariants},
    tooltip::Tooltip,
};
use gpui_kit::{prelude::FluentBuilder, *};
use system_pulse_model::{PhysicalUnit, Quantity, Screen};

fn mini_level(
    label: &str,
    channel: &Channel,
    state: &Data,
    screen: Screen,
    cx: &App,
) -> AnyElement {
    let color = accent(screen, cx);
    div()
        .id(SharedString::from(format!("summary-meter:{label}")))
        .flex()
        .flex_col()
        .gap_2()
        .items_center()
        .flex_1()
        .min_w_0()
        .tooltip({
            let detail = format!(
                "{} · {}{}",
                channel.device,
                channel.label,
                if matches!(channel.quantity, Quantity::Percentage | Quantity::Capacity) {
                    ""
                } else {
                    " · 仪表按当前图表范围缩放"
                }
            );
            move |window, cx| Tooltip::new(detail.clone()).build(window, cx)
        })
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(label.to_owned()),
        )
        .child(
            segmented_meter(
                format!("summary-level:{label}"),
                data::current_ratio(channel, state),
                color,
                true,
                cx,
            )
            .h(px(150.)),
        )
        .child(
            div()
                .text_size(px(11.))
                .font_family(cx.theme().mono_font_family.clone())
                .text_color(color)
                .text_center()
                .whitespace_nowrap()
                .child(channel.value(state)),
        )
        .into_any_element()
}

fn subsystem(
    title: &str,
    screen: Screen,
    channel: Option<Channel>,
    state: &Data,
    cx: &App,
) -> AnyElement {
    let color = accent(screen, cx);
    let unavailable = if matches!(screen, Screen::Energy | Screen::Thermals) && channel.is_none() {
        data::selected_environmental_channel(state, screen)
            .filter(|channel| data::unavailable_detail(channel, state).is_some())
    } else {
        None
    };
    let label = channel
        .as_ref()
        .map(|channel| channel.value(state))
        .unwrap_or_else(|| "不可用".into());
    let detail = channel
        .as_ref()
        .map(|channel| channel.device.clone())
        .or_else(|| {
            unavailable
                .as_ref()
                .map(|channel| format!("{} · {}", channel.device, channel.label))
        })
        .unwrap_or_else(|| "没有可用传感器".into());
    let value = if let Some(channel) = &unavailable {
        let detail = data::unavailable_detail(channel, state)
            .unwrap_or_else(|| format!("{} · {} · 不可用", channel.device, channel.label));
        let tooltip = detail.clone();
        crate::meters::metric_text(
            format!("summary-value:{}", screen.id()),
            detail,
            "不可用".into(),
        )
        .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
        .font_family(cx.theme().mono_font_family.clone())
        .text_size(px(if screen == Screen::Disks { 12. } else { 16. }))
        .text_color(color)
    } else {
        crate::meters::metric_label(format!("summary-value:{}", screen.id()), label)
            .font_family(cx.theme().mono_font_family.clone())
            .text_size(px(if screen == Screen::Disks { 12. } else { 16. }))
            .text_color(color)
    };
    let channels: Vec<_> = if matches!(screen, Screen::Disks | Screen::Network) {
        data::selected_device(state, screen)
            .map(|id| {
                let suffixes = if screen == Screen::Disks {
                    ["read", "write"]
                } else {
                    ["rx", "tx"]
                };
                suffixes
                    .into_iter()
                    .filter_map(|suffix| data::find(state, &id, suffix))
                    .collect()
            })
            .unwrap_or_default()
    } else if let Some(channel) = channel {
        vec![channel]
    } else {
        unavailable.clone().into_iter().collect()
    };
    let secondary_color = accent(Screen::Thermals, cx);
    let chart_series = channels
        .iter()
        .enumerate()
        .map(|(index, channel)| {
            series(
                channel,
                state,
                if index == 0 { color } else { secondary_color },
            )
        })
        .collect();
    section(cx)
        .gap_2()
        .p_2()
        .border_color(color.opacity(0.4))
        .bg(color.opacity(0.055))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(heading(title.to_owned(), 19., cx))
                .child(value),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(palette(cx).muted)
                .overflow_hidden()
                .text_ellipsis()
                .child(detail),
        )
        .child(history_chart(
            format!("summary-history:{}", screen.id()),
            chart_series,
            120.,
            (screen == Screen::Gpu).then_some((0., 100.)),
            cx,
        ))
        .when(matches!(screen, Screen::Disks | Screen::Network), |view| {
            view.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .children(channels.iter().enumerate().map(|(index, channel)| {
                        crate::meters::metric_label(
                            format!("summary-rate:{}", channel.sensor),
                            format!("{} · {}", channel.label, channel.value(state)),
                        )
                        .text_size(px(11.))
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_color(if index == 0 {
                            color
                        } else {
                            secondary_color
                        })
                    })),
            )
        })
        .into_any_element()
}

/// Retain full source diagnostics for hover and accessibility while the Summary row shows a compact value.
fn memory_metric_detail(sample: Option<&system_pulse_model::Sample>, scope: &str) -> String {
    format!("{}\n{scope}", crate::meters::value(sample))
}

/// Keep present memory sensors visible in Summary unless the user hid them, including unavailable readings.
fn memory_status_channel(data: &Data, suffix: &str) -> Option<Channel> {
    let id = format!("memory:host/{suffix}");
    data::channels(data).into_iter().find(|channel| {
        channel.sensor == id && data::sensor_visible(data, &channel.monitor, &channel.sensor)
    })
}

pub(crate) fn top_processes(state: &Data) -> Vec<&crate::live::ProcessView> {
    let mut rows: Vec<_> = state.processes.iter().collect();
    rows.sort_by(|a, b| {
        b.numeric[0]
            .unwrap_or(-1.)
            .total_cmp(&a.numeric[0].unwrap_or(-1.))
            .then_with(|| a.identity.cmp(&b.identity))
    });
    rows.truncate(8);
    rows
}

pub(crate) fn render(
    state: &Data,
    width: f32,
    target: WeakEntity<crate::screens::ScreenView>,
    focus: &std::collections::BTreeMap<operlith_infra_system::ProcessIdentity, FocusHandle>,
    cx: &App,
) -> AnyElement {
    let cpu = data::find(state, "cpu:host", "usage");
    let clock = data::highest_current(
        state,
        &data::monitor_channels(state, "cpu:host")
            .into_iter()
            .filter(|channel| {
                channel.quantity == Quantity::Frequency && channel.unit == PhysicalUnit::Hertz
            })
            .collect::<Vec<_>>(),
    );
    let temperature = data::highest_current(
        state,
        &data::by_quantity(state, Quantity::Temperature, PhysicalUnit::Celsius),
    );
    let gpu =
        data::selected_device(state, Screen::Gpu).and_then(|id| data::find(state, &id, "usage"));
    let meter_channels = [
        ("CPU", cpu.as_ref(), Screen::Cpu),
        ("频率", clock.as_ref(), Screen::Thermals),
        ("温度", temperature.as_ref(), Screen::Energy),
        ("GPU", gpu.as_ref(), Screen::Gpu),
    ];
    let has_meters = meter_channels
        .iter()
        .any(|(_, channel, _)| channel.is_some());
    let meter_width = if width < 620. { width } else { 245. };
    let overview_width = if has_meters && width >= 620. {
        width - meter_width - 12.
    } else {
        width
    };
    let levels = section(cx)
        .debug_selector(|| "summary-meter-card".into())
        .gap_2()
        .w(px(meter_width))
        .min_w(px(meter_width))
        .flex_none()
        .child(
            div()
                .flex()
                .gap_2()
                .children(
                    meter_channels
                        .into_iter()
                        .filter_map(|(label, channel, screen)| {
                            channel.map(|channel| mini_level(label, channel, state, screen, cx))
                        }),
                ),
        );
    let inline_processes = width >= 1100. && cpu.is_some();
    let top_width = if inline_processes {
        (overview_width - 12.) * 0.52
    } else {
        overview_width
    };
    let cpu_color = accent(Screen::Cpu, cx);
    let overview = section(cx)
        .debug_selector(|| "summary-cpu-card".into())
        .gap_2()
        .w(px(top_width))
        .flex_none()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(heading("处理器概览", 20., cx))
                .child(
                    crate::meters::metric_label(
                        "summary-cpu".into(),
                        cpu.as_ref()
                            .map(|channel| channel.value(state))
                            .unwrap_or_else(|| "等待数据".into()),
                    )
                    .text_size(px(24.))
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(cpu_color),
                ),
        )
        .when_some(cpu, |view, cpu| {
            view.child(chart(&cpu, state, cpu_color, 150., cx))
        })
        .child(
            div()
                .text_size(px(12.))
                .text_color(palette(cx).muted)
                .child(format!(
                    "逻辑处理器趋势图：{} 个",
                    data::cpu_cores(state).len()
                )),
        );
    let process_width = if inline_processes {
        overview_width - 12. - top_width
    } else {
        width
    };
    let top_processes = top_processes(state);
    let processes =
        section(cx)
            .gap_2()
            .w(px(process_width))
            .flex_none()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(heading("处理器占用较高的进程", 18., cx))
                    .child(
                        crate::meters::metric_label(
                            "summary-process-total".into(),
                            format!("{} 个进程", state.process_count()),
                        )
                        .text_size(px(11.))
                        .text_color(palette(cx).muted),
                    ),
            )
            .child(
                div()
                    .flex()
                    .px_1()
                    .gap_2()
                    .text_size(px(11.))
                    .text_color(palette(cx).muted)
                    .child(
                        div()
                            .w(px(68.))
                            .flex_none()
                            .whitespace_nowrap()
                            .child("PID"),
                    )
                    .child(div().flex_1().min_w_0().child("进程名称"))
                    .child(div().w(px(80.)).flex_none().text_right().child("CPU")),
            )
            .child(
                div().flex().flex_col().children(
                    top_processes
                        .into_iter()
                        .take(8)
                        .enumerate()
                        .map(|(index, row)| {
                            let target = target.clone();
                            let identity = row.identity.clone();
                            let handle = focus.get(&identity).cloned();
                            let name = row.cells.get(1).cloned().unwrap_or_default();
                            let cpu = row.cells.get(2).cloned().unwrap_or_default();
                            let id = format!(
                                "summary-process:{}:{}",
                                row.identity.pid, row.identity.start_time_ticks
                            );
                            let name_id = format!("{id}:name");
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_1()
                                .h(px(23.))
                                .text_size(px(12.))
                                .when(index % 2 == 0, |view| view.bg(cpu_color.opacity(0.075)))
                                .child(
                                    crate::meters::metric_label(
                                        format!("{id}:pid"),
                                        row.identity.pid.to_string(),
                                    )
                                    .w(px(68.))
                                    .flex_none()
                                    .whitespace_nowrap()
                                    .font_family(cx.theme().mono_font_family.clone()),
                                )
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "summary-process-open:{}:{}",
                                        identity.pid, identity.start_time_ticks
                                    )))
                                    .small()
                                    .ghost()
                                    .when_some(handle.as_ref(), |button, handle| {
                                        button.track_focus(handle)
                                    })
                                    .accessibility_label(format!(
                                        "查看 {name}（PID {}）",
                                        identity.pid
                                    ))
                                    .debug_selector(move || name_id.clone())
                                    .flex_1()
                                    .min_w_0()
                                    .px_0()
                                    .child(
                                        div().w_full().min_w_0().truncate().text_left().child(name),
                                    )
                                    .on_click(
                                        move |_, window, cx| {
                                            let _ = target.update(cx, |view, cx| {
                                                view.open_summary_process(
                                                    identity.clone(),
                                                    window,
                                                    cx,
                                                );
                                            });
                                        },
                                    ),
                                )
                                .child(
                                    crate::meters::metric_label(format!("{id}:cpu"), cpu)
                                        .w(px(80.))
                                        .flex_none()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .text_right()
                                        .text_color(cpu_color),
                                )
                        }),
                ),
            );
    let memory = data::find(state, "memory:host", "used");
    let memory_color = accent(Screen::Memory, cx);
    let memory_section = section(cx)
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(heading("内存使用率", 23., cx))
                .child(
                    crate::meters::metric_label(
                        "summary-memory".into(),
                        memory
                            .as_ref()
                            .map(|channel| channel.value(state))
                            .unwrap_or_else(|| "等待数据".into()),
                    )
                    .text_size(px(19.))
                    .text_color(memory_color)
                    .font_family(cx.theme().mono_font_family.clone()),
                ),
        )
        .when_some(memory, |view, memory| {
            view.child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        segmented_meter(
                            "summary-memory-level",
                            data::current_ratio(&memory, state),
                            memory_color,
                            true,
                            cx,
                        )
                        .h(px(105.))
                        .gap(px(1.)),
                    )
                    .child(div().flex_1().min_w_0().child(chart(
                        &memory,
                        state,
                        memory_color,
                        105.,
                        cx,
                    ))),
            )
        })
        .child(
            div().flex().flex_wrap().gap_3().children(
                ["available", "cache", "swap"]
                    .into_iter()
                    .filter_map(|suffix| {
                        let channel = memory_status_channel(state, suffix)?;
                        let selector = format!("summary-memory:{suffix}");
                        let detail = memory_metric_detail(channel.latest(state), &channel.scope);
                        let tooltip = detail.clone();
                        let metric = crate::meters::metric_text(
                            format!("summary-memory-value:{suffix}"),
                            detail,
                            channel.value(state),
                        )
                        .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx));
                        Some(
                            div()
                                .id(SharedString::from(format!("summary-memory-row:{suffix}")))
                                .debug_selector(move || selector.clone())
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .gap_2()
                                .text_size(px(12.))
                                .child(
                                    div()
                                        .text_color(palette(cx).muted)
                                        .child(channel.label.clone()),
                                )
                                .child(metric),
                        )
                    }),
            ),
        );
    let disk = data::selected_device(state, Screen::Disks)
        .and_then(|id| data::find(state, &id, "capacity"));
    let network =
        data::selected_device(state, Screen::Network).and_then(|id| data::find(state, &id, "rx"));
    let power = data::selected_channel(state, Screen::Energy);
    let gpu =
        data::selected_device(state, Screen::Gpu).and_then(|id| data::find(state, &id, "usage"));
    let tiles: Vec<_> = [
        ("磁盘", Screen::Disks, disk),
        ("网络", Screen::Network, network),
        ("功耗", Screen::Energy, power),
        ("GPU", Screen::Gpu, gpu),
        ("温度", Screen::Thermals, temperature),
    ]
    .into_iter()
    .filter(|(_, screen, channel)| {
        matches!(screen, Screen::Energy | Screen::Thermals) || channel.is_some()
    })
    .collect();
    // 每张图保留至少 280px，另计卡片内边距和边框。
    // 较宽页面使用五列，空间不足时依次使用三列和两列。
    let columns = if width >= 5. * 320. + 4. * 12. {
        5
    } else if width >= 3. * (280. + 18.) + 2. * 12. {
        3
    } else {
        2
    };
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(12.))
                .when(has_meters, |row| row.child(levels))
                .child(overview)
                .child(processes),
        )
        .child(memory_section)
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .children(tiles.chunks(columns).map(|row| {
                    div()
                        .grid()
                        .grid_cols(row.len() as u16)
                        .gap_3()
                        .children(row.iter().map(|(title, screen, channel)| {
                            subsystem(title, *screen, channel.clone(), state, cx)
                        }))
                })),
        )
        .into_any_element()
}

#[cfg(test)]
#[path = "screen_summary/tests.rs"]
mod tests;
