//! 清理测试仅使用临时数据库和媒体文件，不访问系统剪贴板。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use operlith_domain::entities::{CapturedClip, ClipId, ClipItem, ClipKind, ClipSource};
use operlith_domain::error::{DomainError, Result};
use operlith_domain::traits::{ClipboardDriver, Storage as _};
use operlith_infra_storage::RedbStorage;

use super::super::ClipboardService;

struct TestMedia {
    directory: PathBuf,
}

impl ClipboardDriver for TestMedia {
    fn change_count(&self) -> i64 {
        unreachable!("清理测试不读取系统剪贴板")
    }

    fn own_change_count(&self) -> i64 {
        unreachable!("清理测试不读取系统剪贴板")
    }

    fn read(&self) -> Result<Option<CapturedClip>> {
        unreachable!("清理测试不读取系统剪贴板")
    }

    fn write_text(&self, _: &str, _: Option<&[u8]>) -> Result<()> {
        unreachable!("清理测试不写入系统剪贴板")
    }

    fn write_image_png(&self, _: &[u8]) -> Result<()> {
        unreachable!("清理测试不写入系统剪贴板")
    }

    fn write_files(&self, _: &[String]) -> Result<()> {
        unreachable!("清理测试不写入系统剪贴板")
    }

    fn frontmost_app(&self) -> Option<ClipSource> {
        unreachable!("清理测试不访问系统应用")
    }

    fn app_icon_png(&self, _: &str) -> Option<Arc<Vec<u8>>> {
        unreachable!("清理测试不访问系统应用")
    }

    fn persist_media(&self, _: &str, _: &[u8]) -> Result<String> {
        unreachable!("测试直接准备临时媒体")
    }

    fn read_media(&self, _: &str) -> Result<Vec<u8>> {
        unreachable!("清理测试不读取媒体内容")
    }

    fn list_media(&self) -> Result<Vec<String>> {
        std::fs::read_dir(&self.directory)
            .map_err(|error| DomainError::Storage(error.to_string()))?
            .map(|entry| {
                entry
                    .map(|entry| entry.path().to_string_lossy().into_owned())
                    .map_err(|error| DomainError::Storage(error.to_string()))
            })
            .collect()
    }

    fn remove_media(&self, path: &str) -> Result<()> {
        if Path::new(path).parent() != Some(self.directory.as_path()) {
            return Err(DomainError::Storage("测试媒体路径超出临时目录".into()));
        }
        std::fs::remove_file(path).map_err(|error| DomainError::Storage(error.to_string()))
    }

    fn clear_media(&self) -> Result<()> {
        unreachable!("测试只清理孤立媒体")
    }

    fn accessibility_trusted(&self, _: bool) -> bool {
        unreachable!("清理测试不访问系统权限")
    }

    fn paste_to_app(&self, _: Option<&str>) -> Result<()> {
        unreachable!("清理测试不访问系统应用")
    }

    fn open_url(&self, _: &str) -> Result<()> {
        unreachable!("清理测试不打开链接")
    }

    fn reveal_in_file_manager(&self, _: &[String]) -> Result<()> {
        unreachable!("清理测试不打开文件管理器")
    }

    fn paths_exist(&self, _: &[String]) -> bool {
        unreachable!("清理测试不检查外部路径")
    }
}

fn image_item(image: &Path, thumb: &Path) -> ClipItem {
    let now = chrono::Utc::now();
    ClipItem {
        id: ClipId::new(),
        kind: ClipKind::Image,
        text: None,
        rtf: None,
        image_path: Some(image.to_string_lossy().into_owned()),
        thumb_path: Some(thumb.to_string_lossy().into_owned()),
        image_dims: None,
        files: Vec::new(),
        preview: "测试图片".into(),
        source: None,
        byte_size: 4,
        content_hash: "synthetic-image".into(),
        created_at: now,
        last_used_at: now,
    }
}

#[test]
fn cleanup_keeps_referenced_media_and_removes_orphans()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    smol::block_on(async {
        let temp = tempfile::tempdir()?;
        let media = temp.path().join("media");
        std::fs::create_dir(&media)?;
        let image = media.join("kept.img");
        let thumb = media.join("kept.thumb");
        let orphan = media.join("orphan.img");
        for path in [&image, &thumb, &orphan] {
            std::fs::write(path, b"test")?;
        }
        let storage = Arc::new(RedbStorage::open_with_key(
            &temp.path().join("test.redb"),
            &[7; 32],
        )?);
        storage.clip_save(&image_item(&image, &thumb)).await?;
        let service = ClipboardService::new(Arc::new(TestMedia { directory: media }), storage);

        assert_eq!(service.cleanup_orphans().await?, 1);
        assert_eq!(std::fs::read(image)?, b"test");
        assert_eq!(std::fs::read(thumb)?, b"test");
        assert!(!orphan.exists());
        Ok(())
    })
}

#[test]
fn cleanup_with_empty_store_removes_media_referenced_by_another_store()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    smol::block_on(async {
        let temp = tempfile::tempdir()?;
        let media = temp.path().join("media");
        std::fs::create_dir(&media)?;
        let image = media.join("user.img");
        let thumb = media.join("user.thumb");
        std::fs::write(&image, b"test")?;
        std::fs::write(&thumb, b"test")?;
        let owner = RedbStorage::open_with_key(&temp.path().join("owner.redb"), &[7; 32])?;
        let item = image_item(&image, &thumb);
        owner.clip_save(&item).await?;
        let empty = RedbStorage::open_with_key(&temp.path().join("empty.redb"), &[7; 32])?;
        let service =
            ClipboardService::new(Arc::new(TestMedia { directory: media }), Arc::new(empty));

        assert_eq!(service.cleanup_orphans().await?, 2);
        assert!(!image.exists());
        assert!(!thumb.exists());
        assert!(owner.clip_get(&item.id).await?.is_some());
        Ok(())
    })
}
