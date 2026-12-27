//! Debug UI 验收的专用数据目录。正式构建不读取测试环境变量。

#[cfg(any(debug_assertions, test))]
use std::{
    ffi::OsString,
    fs,
    io::{self, Write as _},
    path::{Component, Path, PathBuf},
};

#[cfg(any(debug_assertions, test))]
const MARKER: &str = ".operlith-ui-test-v1";
#[cfg(any(debug_assertions, test))]
const MARKER_CONTENT: &[u8] = b"operlith-ui-test-v1\n";

/// 在任何日志、存储或系统服务初始化前核验测试目录。
pub(super) fn ui_test_data_dir() -> Result<Option<std::path::PathBuf>, std::io::Error> {
    #[cfg(debug_assertions)]
    {
        resolve_test_directory(true, std::env::var_os("OPERLITH_UI_TEST_DATA_DIR"))
    }
    #[cfg(not(debug_assertions))]
    {
        Ok(None)
    }
}

#[cfg(any(debug_assertions, test))]
fn resolve_test_directory(debug: bool, requested: Option<OsString>) -> io::Result<Option<PathBuf>> {
    let Some(requested) = requested.filter(|_| debug) else {
        return Ok(None);
    };
    let path = PathBuf::from(requested);
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
        || path.parent().is_none()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "UI 测试目录必须是无父目录跳转的绝对路径",
        ));
    }
    validate_path_components(&path)?;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("测试目录缺少父目录"))?;
    let parent = parent.canonicalize()?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("测试目录缺少名称"))?;
    let path = parent.join(name);
    if let Some(dirs) = directories::ProjectDirs::from("app", "likanug", "operlith") {
        let production = canonicalize_existing_ancestor(dirs.data_dir())?;
        if path.starts_with(&production) || production.starts_with(&path) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "测试目录与用户数据目录重叠",
            ));
        }
    }
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_dir() && !is_link(&metadata) => {}
        Ok(_) => return Err(io::Error::other("测试目录必须是普通目录")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => create_private_directory(&path)?,
        Err(error) => return Err(error),
    }
    prepare_test_directory(&path)?;
    Ok(Some(path))
}

#[cfg(any(debug_assertions, test))]
fn canonicalize_existing_ancestor(path: &Path) -> io::Result<PathBuf> {
    if path.exists() {
        return path.canonicalize();
    }
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("路径没有父目录"))?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("路径没有文件名"))?;
    Ok(canonicalize_existing_ancestor(parent)?.join(name))
}

#[cfg(any(debug_assertions, test))]
fn validate_path_components(path: &Path) -> io::Result<()> {
    let mut current = PathBuf::new();
    for part in path.components() {
        current.push(part.as_os_str());
        if matches!(part, Component::Prefix(_)) {
            continue;
        }
        match fs::symlink_metadata(&current) {
            Ok(metadata) if is_link(&metadata) => {
                if !trusted_macos_temp_alias(&current) {
                    return Err(io::Error::other("测试目录路径不能包含符号链接或重解析点"));
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound && current == path => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(any(debug_assertions, test))]
fn trusted_macos_temp_alias(path: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        match path.to_str() {
            Some("/tmp") => path
                .canonicalize()
                .is_ok_and(|target| target == Path::new("/private/tmp")),
            Some("/var") => path
                .canonicalize()
                .is_ok_and(|target| target == Path::new("/private/var")),
            _ => false,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        false
    }
}

#[cfg(any(debug_assertions, test))]
fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

#[cfg(any(debug_assertions, test))]
fn prepare_test_directory(path: &Path) -> io::Result<()> {
    let mut entries = fs::read_dir(path)?;
    if entries.next().is_none() {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let mut marker = options.open(path.join(MARKER))?;
        return marker.write_all(MARKER_CONTENT);
    }
    let marker = path.join(MARKER);
    let metadata = fs::symlink_metadata(&marker)
        .map_err(|_| io::Error::other("非空测试目录缺少 Operlith UI 测试标记"))?;
    validate_entry(&metadata)?;
    if !metadata.is_file()
        || metadata.len() != MARKER_CONTENT.len() as u64
        || fs::read(&marker)? != MARKER_CONTENT
    {
        return Err(io::Error::other("非 Operlith UI 测试目录"));
    }
    for entry in fs::read_dir(path)? {
        let name = entry?.file_name();
        if ![MARKER, "operlith.redb", "logs", "plugins"]
            .iter()
            .any(|allowed| name == *allowed)
        {
            return Err(io::Error::other("测试目录包含未识别的数据"));
        }
    }
    validate_test_tree(path)
}

#[cfg(any(debug_assertions, test))]
fn create_private_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    {
        fs::DirBuilder::new().create(path)
    }
}

#[cfg(any(debug_assertions, test))]
fn validate_entry(metadata: &fs::Metadata) -> io::Result<()> {
    if is_link(metadata) || (!metadata.is_file() && !metadata.is_dir()) {
        return Err(io::Error::other("测试目录包含链接或特殊文件"));
    }
    #[cfg(unix)]
    if metadata.is_file() {
        use std::os::unix::fs::MetadataExt as _;
        if metadata.nlink() != 1 {
            return Err(io::Error::other("测试目录包含硬链接文件"));
        }
    }
    Ok(())
}

/// 复用目录前检查所有现有文件，避免测试日志和插件写入跟随链接。
#[cfg(any(debug_assertions, test))]
fn validate_test_tree(path: &Path) -> io::Result<()> {
    let mut directories = vec![path.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let metadata = fs::symlink_metadata(entry.path())?;
            validate_entry(&metadata)?;
            if metadata.is_dir() {
                directories.push(entry.path());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
