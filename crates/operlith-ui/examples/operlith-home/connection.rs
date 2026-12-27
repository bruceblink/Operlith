//! Connect 仅模拟本地会话状态。此模块不读取凭据，也不建立网络连接。

pub(super) const ALIAS_LIMIT: usize = 48;
pub(super) const DEFAULT_ALIAS: &str = "Atlas demo";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Session {
    #[default]
    Idle,
    Open,
    Closed,
}

/// 状态在当前窗口内保留，关闭标签不会销毁原型中的连接配置。
pub(super) struct ConnectionState {
    pub(super) alias: String,
    pub(super) checked: bool,
    pub(super) session: Session,
    pub(super) outcome: &'static str,
    pub(super) planned_open: bool,
}

impl Default for ConnectionState {
    fn default() -> Self {
        Self {
            alias: DEFAULT_ALIAS.into(),
            checked: false,
            session: Session::Idle,
            outcome: "No session created",
            planned_open: false,
        }
    }
}

impl ConnectionState {
    pub(super) fn edit(&mut self, alias: &str) {
        if self.session != Session::Open && self.alias != alias {
            self.alias = alias.into();
            self.checked = false;
        }
    }

    pub(super) fn can_inspect(&self) -> bool {
        self.session != Session::Open && !self.alias.trim().is_empty()
    }

    pub(super) fn can_open(&self) -> bool {
        self.session != Session::Open && self.checked
    }

    pub(super) fn inspect(&mut self) -> bool {
        if !self.can_inspect() {
            return false;
        }
        self.checked = true;
        self.outcome = "Fixture inspected locally. No handshake attempted.";
        self.planned_open = false;
        true
    }

    pub(super) fn open(&mut self) -> bool {
        if !self.can_open() {
            return false;
        }
        self.session = Session::Open;
        self.outcome = "Sample session opened in memory only. No SSH transport.";
        self.planned_open = false;
        true
    }

    pub(super) fn close(&mut self) -> bool {
        if self.session != Session::Open {
            return false;
        }
        self.session = Session::Closed;
        self.outcome = "Sample session closed. No connection or resource existed to release.";
        self.planned_open = false;
        true
    }

    pub(super) fn stage(&self) -> &'static str {
        match self.session {
            Session::Open => "Session open · synthetic",
            Session::Closed => "Session closed · synthetic",
            Session::Idle if self.checked => "Fixture inspected",
            Session::Idle => "Ready for inspection",
        }
    }
}
