//! 列表分页与排序使用已提交的筛选条件。输入草稿只在用户筛选时采用。

use super::*;
use operlith_domain::entities::{
    ContainerResourceSort, ContainerSortColumn, ImageSortColumn, NetworkSortColumn,
    VolumeSortColumn,
};

#[derive(Clone, Copy)]
pub(super) struct ResourcePageInfo {
    pub page: usize,
    pub total: usize,
    pub shown: usize,
    pub has_more: bool,
}

impl ContainerView {
    pub(super) fn apply_resource_filter(&mut self, cx: &mut Context<Self>) {
        self.sync_resource_search(cx);
        let search =
            (!self.resource_search.trim().is_empty()).then(|| self.resource_search.clone());
        if self.resource_applied_search != search {
            self.resource_applied_search = search;
            self.resource_page = 1;
        }
        self.refresh(cx);
    }

    pub(super) fn clear_resource_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.resource_search.clear();
        if let Some(input) = &self.resource_search_input {
            input.update(cx, |state, cx| state.set_value("", window, cx));
        }
        self.resource_applied_search = None;
        self.resource_page = 1;
        self.refresh(cx);
    }

    pub(super) fn resource_page_info(&self) -> Option<ResourcePageInfo> {
        fn info<T>(page: &ContainerPage<T>) -> ResourcePageInfo {
            ResourcePageInfo {
                page: page.page,
                total: page.total,
                shown: page.items.len(),
                has_more: page.has_more,
            }
        }
        match self.section {
            ContainerSection::Containers => self.containers.as_ref().map(info),
            ContainerSection::Images => self.images.as_ref().map(info),
            ContainerSection::Networks => self.networks.as_ref().map(info),
            ContainerSection::Volumes => self.volumes.as_ref().map(info),
            _ => None,
        }
    }

    pub(super) fn change_resource_page(&mut self, next: bool, cx: &mut Context<Self>) {
        let has_more = self.resource_page_info().is_some_and(|info| info.has_more);
        if self.initial_resource_loading()
            || (next && !has_more)
            || (!next && self.resource_page <= 1)
        {
            return;
        }
        self.resource_page = if next {
            self.resource_page + 1
        } else {
            self.resource_page - 1
        };
        self.refresh(cx);
    }

    pub(super) fn render_resource_pagination(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.service.as_ref()?;
        let info = self.resource_page_info();
        if info.is_none() && self.resource_page == 1 && !self.loading {
            return None;
        }
        let disabled = self.initial_resource_loading() || self.service.is_none();
        Some(
            operlith_ui::responsive_toolbar()
                .id("container-resource-pagination")
                .debug_selector(|| "container-resource-pagination".into())
                .flex_none()
                .items_center()
                .child(
                    operlith_ui::clickable_button("container-resource-prev-page")
                        .debug_selector(|| "container-resource-prev-page".into())
                        .ghost()
                        .small()
                        .label("上一页")
                        .disabled(disabled || self.resource_page <= 1)
                        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                            view.change_resource_page(false, cx)
                        })),
                )
                .child(div().text_sm().child(format!(
                    "第 {} 页",
                    info.map_or(self.resource_page, |page| page.page)
                )))
                .child(
                    operlith_ui::clickable_button("container-resource-next-page")
                        .debug_selector(|| "container-resource-next-page".into())
                        .ghost()
                        .small()
                        .label("下一页")
                        .disabled(disabled || !info.is_some_and(|page| page.has_more))
                        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                            view.change_resource_page(true, cx)
                        })),
                )
                .child(div().text_sm().child(self.page_summary()))
                .into_any_element(),
        )
    }

    pub(super) fn page_summary(&self) -> String {
        let Some(info) = self.resource_page_info() else {
            return "尚未取得分页结果".into();
        };
        match self.resource_scan {
            Some(ContainerScan::Complete { scanned }) => {
                format!(
                    "已扫描 {scanned} 项 · 匹配 {} 项 · 本页 {} 项",
                    info.total, info.shown
                )
            }
            Some(ContainerScan::Truncated { scanned, limit }) => format!(
                "已扫描 {scanned} 项（上限 {limit}）· 范围内匹配 {} 项 · 本页 {} 项 · 结果可能不完整",
                info.total, info.shown
            ),
            _ => format!(
                "本页 {} 项 · 驱动报告匹配 {} 项 · 扫描范围未知",
                info.shown, info.total
            ),
        }
    }

    pub(super) fn resource_sort<C>(
        &self,
        kind: &str,
        column: impl FnOnce(&str) -> Option<C>,
    ) -> Option<ContainerResourceSort<C>> {
        let sort = self.resource_sorts.get(kind)?;
        Some(ContainerResourceSort {
            column: column(sort.column)?,
            ascending: sort.ascending,
        })
    }

    pub(super) fn container_sort(&self) -> Option<ContainerResourceSort<ContainerSortColumn>> {
        self.resource_sort("container", |column| {
            Some(match column {
                "name" => ContainerSortColumn::Name,
                "image" => ContainerSortColumn::Image,
                "status" => ContainerSortColumn::Status,
                "ports" => ContainerSortColumn::Ports,
                "networks" => ContainerSortColumn::Networks,
                _ => return None,
            })
        })
    }

    pub(super) fn image_sort(&self) -> Option<ContainerResourceSort<ImageSortColumn>> {
        self.resource_sort("image", |column| {
            Some(match column {
                "reference" => ImageSortColumn::Reference,
                "id" => ImageSortColumn::Id,
                "size" => ImageSortColumn::Size,
                "containers" => ImageSortColumn::Containers,
                "platform" => ImageSortColumn::Platform,
                _ => return None,
            })
        })
    }

    pub(super) fn network_sort(&self) -> Option<ContainerResourceSort<NetworkSortColumn>> {
        self.resource_sort("network", |column| {
            Some(match column {
                "name" => NetworkSortColumn::Name,
                "driver" => NetworkSortColumn::Driver,
                "scope" => NetworkSortColumn::Scope,
                "containers" => NetworkSortColumn::Containers,
                "subnets" => NetworkSortColumn::Subnets,
                _ => return None,
            })
        })
    }

    pub(super) fn volume_sort(&self) -> Option<ContainerResourceSort<VolumeSortColumn>> {
        self.resource_sort("volume", |column| {
            Some(match column {
                "name" => VolumeSortColumn::Name,
                "driver" => VolumeSortColumn::Driver,
                "scope" => VolumeSortColumn::Scope,
                "containers" => VolumeSortColumn::Containers,
                "size" => VolumeSortColumn::Size,
                "mountpoint" => VolumeSortColumn::Mountpoint,
                _ => return None,
            })
        })
    }
}
