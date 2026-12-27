use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

struct TestRoot(PathBuf);

impl TestRoot {
    fn new() -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "operlith-isolation-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for TestRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn release_ignores_test_directory_and_normal_startup_has_no_isolation() -> io::Result<()> {
    let root = TestRoot::new()?;
    let requested = root.0.join("unused");
    assert_eq!(
        resolve_test_directory(false, Some(requested.into_os_string()))?,
        None
    );
    assert_eq!(resolve_test_directory(true, None)?, None);
    assert!(!root.0.join("unused").exists());
    Ok(())
}

#[test]
fn rejects_relative_and_parent_traversal_paths() -> io::Result<()> {
    let root = TestRoot::new()?;
    assert!(resolve_test_directory(true, Some("relative".into())).is_err());
    let traversal = root.0.join("child").join("..").join("test");
    assert!(resolve_test_directory(true, Some(traversal.into_os_string())).is_err());
    Ok(())
}

#[test]
fn creates_and_reuses_only_marked_dedicated_directories() -> io::Result<()> {
    let root = TestRoot::new()?;
    let directory = root.0.join("dedicated");
    let resolved = resolve_test_directory(true, Some(directory.clone().into_os_string()))?;
    assert_eq!(resolved, Some(directory.canonicalize()?));
    std::fs::write(directory.join("operlith.redb"), b"synthetic database")?;
    assert_eq!(
        resolve_test_directory(true, Some(directory.clone().into_os_string()))?,
        resolved
    );
    let unmarked = root.0.join("existing");
    std::fs::create_dir(&unmarked)?;
    std::fs::write(unmarked.join("user-media.png"), b"keep")?;
    assert!(resolve_test_directory(true, Some(unmarked.clone().into_os_string())).is_err());
    assert_eq!(std::fs::read(unmarked.join("user-media.png"))?, b"keep");
    Ok(())
}

#[test]
fn refuses_unrelated_media_even_with_a_new_test_database() -> io::Result<()> {
    let root = TestRoot::new()?;
    let directory = root.0.join("mixed");
    std::fs::create_dir(&directory)?;
    std::fs::write(directory.join("operlith.redb"), b"empty test database")?;
    std::fs::create_dir(directory.join("clipboard"))?;
    std::fs::write(directory.join("clipboard/media.png"), b"existing media")?;
    assert!(resolve_test_directory(true, Some(directory.clone().into_os_string())).is_err());
    assert_eq!(
        std::fs::read(directory.join("clipboard/media.png"))?,
        b"existing media"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn rejects_linked_directory_ancestors_and_nested_files() -> io::Result<()> {
    use std::os::unix::fs::symlink;

    let root = TestRoot::new()?;
    let outside = root.0.join("outside");
    std::fs::create_dir(&outside)?;
    let link = root.0.join("link");
    symlink(&outside, &link)?;
    assert!(resolve_test_directory(true, Some(link.clone().into_os_string())).is_err());
    assert!(resolve_test_directory(true, Some(link.join("child").into_os_string())).is_err());
    let directory = root.0.join("dedicated");
    resolve_test_directory(true, Some(directory.clone().into_os_string()))?;
    std::fs::create_dir(directory.join("plugins"))?;
    symlink(&outside, directory.join("plugins/packages"))?;
    assert!(resolve_test_directory(true, Some(directory.into_os_string())).is_err());
    assert!(!outside.join("child").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn rejects_hard_linked_test_database() -> io::Result<()> {
    let root = TestRoot::new()?;
    let directory = root.0.join("dedicated");
    resolve_test_directory(true, Some(directory.clone().into_os_string()))?;
    let outside = root.0.join("user-data");
    std::fs::write(&outside, b"keep")?;
    std::fs::hard_link(&outside, directory.join("operlith.redb"))?;
    assert!(resolve_test_directory(true, Some(directory.into_os_string())).is_err());
    assert_eq!(std::fs::read(outside)?, b"keep");
    Ok(())
}
