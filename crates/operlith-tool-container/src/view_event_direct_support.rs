//! 直接连接已核验的第二引擎时，不使用代理统计判断视图状态。

use super::*;

impl RecoveryView {
    pub(in super::super) fn open_direct(cx: &mut TestAppContext, fixture: &Fixture) -> Self {
        Self::open_mode(cx, fixture.socket.clone(), &fixture.id, false)
    }

    pub(in super::super) fn wait_direct(
        &mut self,
        cx: &TestAppContext,
        stage: &str,
        timeout: Duration,
        ready: impl Fn(&ContainerView) -> bool,
    ) {
        let start = Instant::now();
        loop {
            advance(cx, &mut self.last_tick);
            self.visual.run_until_parked();
            if self.visual.update(|_, app| ready(self.view.read(app))) {
                println!("{stage} 耗时={}ms", start.elapsed().as_millis());
                return;
            }
            assert!(start.elapsed() < timeout, "{stage} 超时");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub(in super::super) fn close_direct(self, cx: &TestAppContext) {
        self.close_when(cx, || true);
    }
}

#[test]
fn independent_resource_match_rejects_wrong_identity_or_writable_mount() {
    for (kind, expected, actual) in [
        ("image", "one", "two|alpine:3.20"),
        ("network", "old", "new|1"),
        ("volume", "vol", "vol|volume|true|/operlith-c0-empty|1"),
    ] {
        assert!(!matches_resource(kind, expected, actual));
    }
}

fn matches_resource(kind: &str, id: &str, observed: &str) -> bool {
    let suffix = match kind {
        "image" => "|alpine:3.20",
        "network" => "|1",
        "volume" => "|volume|false|/operlith-c0-empty|1",
        _ => return false,
    };
    !id.is_empty() && observed.strip_suffix(suffix) == Some(id)
}

impl Fixture {
    /// 使用专属容器的真实关联核对恢复后的视图，不经事件代理，不读取宿主挂载路径。
    pub(in super::super) fn check_resource(&self, kind: &str, id: &str) {
        self.check_resource_state(kind, id, false);
    }

    pub(in super::super) fn check_resource_state(&self, kind: &str, id: &str, paused: bool) {
        assert_eq!(self.verified_paused(), Some(paused));
        let template = match kind {
            "image" => "{{.Image}}|{{.Config.Image}}",
            "network" => {
                r#"{{(index .NetworkSettings.Networks "operlith-c0-stream-5372d56d_resources-net").NetworkID}}|{{len .NetworkSettings.Networks}}"#
            }
            "volume" => {
                "{{with index .Mounts 0}}{{.Name}}|{{.Type}}|{{.RW}}|{{.Destination}}{{end}}|{{len .Mounts}}"
            }
            _ => panic!("非实验资源类型"),
        };
        let output = self
            .docker(&["inspect", "--format", template, &self.id])
            .expect("独立读取专属容器");
        assert!(output.status.success(), "独立读取失败：{kind}");
        let observed = std::str::from_utf8(&output.stdout).expect("读取资源标识");
        assert!(
            matches_resource(kind, id, observed.trim_end()),
            "资源关联不一致：{kind}"
        );
    }
}
