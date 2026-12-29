//! 容器资源分页报告及排序选项。旧分页类型保持原有字段和序列化格式。

use serde::{Deserialize, Serialize};

use super::ContainerPage;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerPageReport<T> {
    /// `page.total` 表示已扫描范围内的匹配数。扫描状态未知时沿用旧驱动的语义。
    pub page: ContainerPage<T>,
    pub scan: ContainerScan,
}

/// 扫描状态只描述资源映射和匹配范围，不保证网络传输或反序列化有界。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContainerScan {
    Unknown,
    Complete { scanned: usize },
    Truncated { scanned: usize, limit: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerResourceSort<C> {
    pub column: C,
    pub ascending: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContainerSortColumn {
    Name,
    Image,
    Status,
    Ports,
    Networks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageSortColumn {
    Reference,
    Id,
    Size,
    Containers,
    Platform,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetworkSortColumn {
    Name,
    Driver,
    Scope,
    Containers,
    Subnets,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VolumeSortColumn {
    Name,
    Driver,
    Scope,
    Containers,
    Size,
    Mountpoint,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::ContainerListQuery;
    use serde_json::json;

    #[test]
    fn legacy_query_and_page_keep_their_serialized_fields() -> serde_json::Result<()> {
        let query = ContainerListQuery::default();
        assert_eq!(
            serde_json::to_value(query)?,
            json!({
                "page": 1, "page_size": 100, "search": null
            })
        );
        let page = ContainerPage {
            items: vec!["item"],
            page: 1,
            page_size: 100,
            total: 1,
            has_more: false,
        };
        assert_eq!(
            serde_json::to_value(page)?,
            json!({
                "items": ["item"], "page": 1, "page_size": 100, "total": 1, "has_more": false
            })
        );
        Ok(())
    }

    #[test]
    fn report_and_typed_sort_round_trip() -> serde_json::Result<()> {
        let report = ContainerPageReport {
            page: ContainerPage {
                items: vec!["item".to_owned()],
                page: 2,
                page_size: 1,
                total: 2,
                has_more: false,
            },
            scan: ContainerScan::Truncated {
                scanned: 20_000,
                limit: 20_000,
            },
        };
        let bytes = serde_json::to_vec(&report)?;
        assert_eq!(
            serde_json::from_slice::<ContainerPageReport<String>>(&bytes)?,
            report
        );
        let sort = ContainerResourceSort {
            column: ContainerSortColumn::Networks,
            ascending: false,
        };
        let bytes = serde_json::to_vec(&sort)?;
        assert_eq!(
            serde_json::from_slice::<ContainerResourceSort<ContainerSortColumn>>(&bytes)?,
            sort
        );
        Ok(())
    }
}
