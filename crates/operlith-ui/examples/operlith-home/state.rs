//! 原生首页的本地状态。资源和活动均为本次预览的合成数据。

use super::tasks::{TaskBook, TaskTarget};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    Home,
    Develop,
    Data,
    Connect,
    Observe,
    Activity,
    Settings,
}

impl Page {
    pub(super) const ALL: [Self; 7] = [
        Self::Home,
        Self::Develop,
        Self::Data,
        Self::Connect,
        Self::Observe,
        Self::Activity,
        Self::Settings,
    ];

    pub(super) const fn title(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Develop => "Develop",
            Self::Data => "Data",
            Self::Connect => "Connect",
            Self::Observe => "Observe",
            Self::Activity => "Activity",
            Self::Settings => "Settings",
        }
    }

    /// 只有工具页面需要独立的资源导航。
    pub(super) const fn has_resources(self) -> bool {
        matches!(
            self,
            Self::Develop | Self::Data | Self::Connect | Self::Observe
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Resource {
    Repo,
    Database,
    Connection,
    Host,
}

impl Resource {
    pub(super) const ALL: [Self; 4] = [Self::Repo, Self::Database, Self::Connection, Self::Host];

    pub(super) const fn index(self) -> usize {
        match self {
            Self::Repo => 0,
            Self::Database => 1,
            Self::Connection => 2,
            Self::Host => 3,
        }
    }

    pub(super) const fn title(self) -> &'static str {
        match self {
            Self::Repo => "atlas-service",
            Self::Database => "Atlas test · PostgreSQL",
            Self::Connection => "Atlas connection fixture",
            Self::Host => "Local demo host",
        }
    }

    pub(super) const fn kind(self) -> &'static str {
        match self {
            Self::Repo => "Git & files",
            Self::Database => "SQL sample",
            Self::Connection => "Connection preview",
            Self::Host => "Diagnostics",
        }
    }

    pub(super) const fn description(self) -> &'static str {
        match self {
            Self::Repo => "Read-only changes · main branch",
            Self::Database => "Fixed 100-row dataset · no database",
            Self::Connection => "Inspect, prepare and close a synthetic session",
            Self::Host => "Synthetic metrics and process samples",
        }
    }

    pub(super) const fn route(self) -> Page {
        match self {
            Self::Repo => Page::Develop,
            Self::Database => Page::Data,
            Self::Connection => Page::Connect,
            Self::Host => Page::Observe,
        }
    }

    fn matches(self, query: &str) -> bool {
        [
            self.title(),
            self.kind(),
            self.description(),
            self.route().title(),
        ]
        .join(" ")
        .to_lowercase()
        .contains(query)
    }
}

pub(super) struct HomeState {
    pub(super) selected: Option<Resource>,
    pub(super) query: String,
    pub(super) page: Page,
    pub(super) dark: bool,
    pub(super) compact: bool,
    pub(super) focus: bool,
    pub(super) details: bool,
    pub(super) resources_open: bool,
    pub(super) recent_open: bool,
    pub(super) status: Option<String>,
    pub(super) activity: Vec<String>,
    pub(super) tabs: Vec<ResourceTab>,
    pub(super) active: Option<Resource>,
    pub(super) tasks: TaskBook,
}

/// 资源身份在窗口会话内稳定；详情状态随资源保存。
pub(super) struct ResourceTab {
    pub(super) resource: Resource,
    details: bool,
}

impl Default for HomeState {
    fn default() -> Self {
        Self {
            selected: Some(Resource::Repo),
            query: String::new(),
            page: Page::Home,
            dark: false,
            compact: false,
            focus: false,
            details: false,
            resources_open: false,
            recent_open: false,
            status: None,
            activity: Vec::new(),
            tabs: Vec::new(),
            active: None,
            tasks: TaskBook::default(),
        }
    }
}

impl HomeState {
    pub(super) fn matching(&self) -> Vec<Resource> {
        let query = self.query.trim().to_lowercase();
        Resource::ALL
            .into_iter()
            .filter(|resource| resource.matches(&query))
            .collect()
    }

    /// 筛选期间优先保留仍可见的选择，否则显示第一项。
    pub(super) fn effective(&self) -> Option<Resource> {
        self.resolved().1
    }

    pub(super) fn resolved(&self) -> (Vec<Resource>, Option<Resource>) {
        let matches = self.matching();
        let selected = self
            .selected
            .filter(|resource| matches.contains(resource))
            .or_else(|| matches.first().copied());
        (matches, selected)
    }

    pub(super) fn set_query(&mut self, query: &str) {
        self.query = query.to_owned();
        self.status = None;
    }

    pub(super) fn select(&mut self, resource: Resource) {
        if self.matching().contains(&resource) {
            let message = format!("Selected {}", resource.title());
            if self.selected != Some(resource) {
                self.selected = Some(resource);
                self.record(message.clone());
            }
            self.status = Some(message);
        }
    }

    pub(super) fn navigate(&mut self, page: Page) {
        if let Some(resource) = Resource::ALL
            .into_iter()
            .find(|resource| resource.route() == page)
        {
            self.open_resource(resource);
            return;
        }
        if self.page == page {
            return;
        }
        self.remember_tab();
        self.status = None;
        if self.page == Page::Home {
            self.query.clear();
        }
        self.page = page;
        self.active = None;
        self.details = false;
        self.resources_open = false;
    }

    fn remember_tab(&mut self) {
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|tab| Some(tab.resource) == self.active)
        {
            tab.details = self.details;
        }
    }

    pub(super) fn open_resource(&mut self, resource: Resource) {
        if self.active == Some(resource) {
            return;
        }
        self.remember_tab();
        if self.page != resource.route() {
            self.resources_open = false;
        }
        if self.page == Page::Home {
            self.query.clear();
        }
        let index = self
            .tabs
            .iter()
            .position(|tab| tab.resource == resource)
            .unwrap_or_else(|| {
                self.tabs.push(ResourceTab {
                    resource,
                    details: false,
                });
                self.tabs.len() - 1
            });
        self.details = self.tabs[index].details;
        self.active = Some(resource);
        self.selected = Some(resource);
        self.page = resource.route();
        self.status = None;
        self.record(format!(
            "Opened {} in {}",
            resource.title(),
            self.page.title()
        ));
    }

    pub(super) fn close_resource(&mut self, resource: Resource) {
        let Some(index) = self.tabs.iter().position(|tab| tab.resource == resource) else {
            return;
        };
        self.tabs.remove(index);
        if self.active != Some(resource) {
            return;
        }
        self.active = None;
        self.details = false;
        if let Some(tab) = self.tabs.get(index.saturating_sub(1)) {
            self.open_resource(tab.resource);
        } else {
            self.page = Page::Home;
            self.status = None;
        }
    }

    pub(super) fn refresh_target(&self) -> TaskTarget {
        self.active
            .map(TaskTarget::Resource)
            .unwrap_or(TaskTarget::Page(self.page))
    }

    /// 活动记录仅保存在当前窗口，限制数量避免长期增长。
    pub(super) fn record(&mut self, message: String) {
        self.activity.insert(0, message);
        self.activity.truncate(50);
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod state_tests;
