//! 连接草稿的测试状态。编辑和停止等待都会更新编号，旧测试不能覆盖新草稿。

pub(super) struct DraftCheck<T> {
    pub(super) generation: u64,
    pub(super) pending: bool,
    pub(super) stopped: bool,
    pub(super) verified: Option<T>,
    pub(super) error: Option<String>,
}

impl<T> Default for DraftCheck<T> {
    fn default() -> Self {
        Self {
            generation: 0,
            pending: false,
            stopped: false,
            verified: None,
            error: None,
        }
    }
}

impl<T> DraftCheck<T> {
    pub(super) fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.pending = false;
        self.stopped = false;
        self.verified = None;
        self.error = None;
    }

    pub(super) fn stop_waiting(&mut self) {
        self.reset();
        self.stopped = true;
    }
}
