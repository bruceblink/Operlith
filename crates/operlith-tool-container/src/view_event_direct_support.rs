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
