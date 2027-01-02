//! RM-0: offscreen only. No SSH session, credentials or sampling.
use gpui_kit::{Context, IntoElement, Render, TestAppContext, Window, div, prelude::*, px, size};

use operlith_domain::entities::ssh_metrics::{Counters, Rates, TimedCounters};
use std::time::Duration;

struct Strip {
    now: Duration,
    target: u64,
    host: &'static str,
    generation: u64,
    sample: TimedCounters,
    rates: Rates,
}

impl Strip {
    fn synthetic() -> Self {
        let prior = Counters {
            source: 1,
            generation: 1,
            sequence: 1,
            uptime: Duration::from_secs(10),
            cpu: Some([0; 8]),
            network: Some([0, 0]),
        };
        let counters = Counters {
            sequence: 2,
            uptime: Duration::from_secs(15),
            cpu: Some([20, 0, 0, 80, 0, 0, 0, 0]),
            network: Some([5120, 0]),
            ..prior
        };
        Self {
            now: Duration::from_secs(5),
            target: 1,
            host: "",
            generation: 1,
            sample: TimedCounters {
                counters,
                started: Duration::from_secs(5),
            },
            rates: counters.since(Some(&prior)),
        }
    }

    fn labels(&self) -> (&'static str, &'static str, Option<String>) {
        if self.sample.counters.source != self.target
            || self.sample.counters.generation != self.generation
        {
            return ("等待采样", "尚无记录", None);
        }
        let stale = self
            .sample
            .check_age(self.now, Duration::from_secs(5))
            .is_err();
        let cpu = self
            .rates
            .execution_percent
            .map_or_else(|_| "等待基线".to_owned(), |v| format!("{v:.1}%"));
        let net = self.rates.bytes_per_second.map_or_else(
            |_| "暂无速率".to_owned(),
            |[rx, tx]| format!("收 {rx:.0} B/s · 发 {tx:.0} B/s"),
        );
        let prefix = if stale { "上次 " } else { "" };
        (
            if stale { "采集过期" } else { "采集中" },
            "10:00:00",
            Some(format!(
                "{prefix}CPU 执行占比 {cpu} · 可用内存 4 GiB · 根盘已用 42% · {net}"
            )),
        )
    }
}

impl Render for Strip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (status, time, metrics) = self.labels();
        let mut row = div()
            .debug_selector(|| "rm-strip".into())
            .w_full()
            .h(px(28.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(8.))
            .text_size(px(12.))
            .child(
                div()
                    .debug_selector(|| "rm-target".into())
                    .child(format!("主机 {}", self.target)),
            )
            .child(
                div()
                    .debug_selector(|| "rm-terminal".into())
                    .child("终端在线"),
            )
            .child(div().debug_selector(|| "rm-sampling".into()).child(status))
            .child(div().debug_selector(|| "rm-time".into()).child(time));
        if window.viewport_size().width >= px(960.)
            && let Some(label) = metrics
        {
            row = row.child(div().debug_selector(|| "rm-metrics".into()).child(label));
        }
        let mut panel = div().size_full().flex().flex_col().justify_end();
        if !self.host.is_empty() {
            let width = window.viewport_size().width;
            let line_len = if width < px(720.) { 28 } else { 56 };
            let chars = self.host.chars().collect::<Vec<_>>();
            let lines = chars
                .chunks(line_len)
                .map(|line| line.iter().collect::<String>())
                .collect::<Vec<_>>()
                .join("\n");
            panel = panel.child(
                div()
                    .debug_selector(|| "rm-host".into())
                    .w_full()
                    .px(px(8.))
                    .text_size(px(12.))
                    .child(lines),
            );
        }
        panel.child(row)
    }
}

#[test]
fn remote_strip_distinguishes_stale_and_another_host() {
    let mut strip = Strip::synthetic();
    let live = strip.labels().2.expect("live metrics");
    assert!(live.starts_with("CPU 执行占比 20.0%") && live.contains("发 0 B/s"));
    strip.now = Duration::from_secs(15);
    let (status, _, stale) = strip.labels();
    assert_eq!(status, "采集过期");
    assert_eq!(stale, Some(format!("上次 {live}")));
    strip.target = 2;
    assert_eq!(strip.labels(), ("等待采样", "尚无记录", None));
}

#[gpui_kit::test]
fn remote_strip_keeps_target_age_and_state_visible(cx: &mut TestAppContext) {
    let (_, ui) = cx.add_window_view(|_, _| Strip::synthetic());
    for width in [360., 720., 1200., 360.] {
        ui.simulate_resize(size(px(width), px(480.)));
        ui.run_until_parked();
        let row = ui.debug_bounds("rm-strip").expect("bottom strip");
        assert_eq!(row.bottom(), px(480.));
        let mut right = px(0.);
        for key in ["rm-target", "rm-terminal", "rm-sampling", "rm-time"] {
            let cell = ui.debug_bounds(key).expect("required status");
            assert!(cell.size.width > px(0.) && cell.origin.x >= right);
            assert!(cell.right() <= px(width) && cell.bottom() <= row.bottom());
            right = cell.right();
        }
        assert_eq!(ui.debug_bounds("rm-metrics").is_some(), width >= 960.);
        if let Some(metrics) = ui.debug_bounds("rm-metrics") {
            assert!(metrics.origin.x >= right && metrics.right() <= px(width));
        }
    }
}

#[test]
fn reconnect_hides_prior_generation_even_on_same_host() {
    let mut strip = Strip::synthetic();
    strip.generation += 1;
    assert_eq!(strip.labels(), ("等待采样", "尚无记录", None));
}

#[gpui_kit::test]
fn long_host_keeps_status_inside_strip(cx: &mut TestAppContext) {
    let (_, ui) = cx.add_window_view(|_, _| Strip {
        host: "production-analytics-primary-replica-az3.ap-northeast-1.example.test",
        ..Strip::synthetic()
    });
    for width in [360., 720., 960., 1200., 360.] {
        ui.simulate_resize(size(px(width), px(480.)));
        ui.run_until_parked();
        let row = ui.debug_bounds("rm-strip").unwrap();
        let host = ui.debug_bounds("rm-host").unwrap();
        assert!(
            host.size.height > px(0.) && host.right() <= px(width) && host.bottom() <= row.origin.y
        );
        let mut right = px(0.);
        for key in ["rm-target", "rm-terminal", "rm-sampling", "rm-time"] {
            let cell = ui.debug_bounds(key).unwrap();
            assert!(
                cell.size.width > px(0.) && cell.origin.x >= right && cell.right() <= px(width),
                "{width}: {key} {cell:?}"
            );
            assert!(
                cell.origin.y >= row.origin.y && cell.bottom() <= row.bottom(),
                "{width}: {key} {cell:?}"
            );
            right = cell.right();
        }
    }
}
