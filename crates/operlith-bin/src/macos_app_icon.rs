//! macOS 裸启动和缺少有效包图标时使用内嵌品牌图标。

use std::path::{Path, PathBuf};

use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSImage};
use objc2_foundation::{NSBundle, NSData, NSString};

const BRAND_SVG: &[u8] = include_bytes!("../../../scripts/icons/operlith.svg");

pub(crate) fn should_install_icon(
    bundle: &Path,
    declared_icon: Option<&str>,
    valid_icon: impl FnOnce(&Path) -> bool,
) -> bool {
    if bundle.extension().and_then(|extension| extension.to_str()) != Some("app") {
        return true;
    }
    let Some(icon) = declared_icon.filter(|icon| !icon.is_empty()) else {
        return true;
    };
    if Path::new(icon).file_name().and_then(|name| name.to_str()) != Some(icon) {
        return true;
    }
    let filename = if icon.ends_with(".icns") {
        icon.to_owned()
    } else {
        format!("{icon}.icns")
    };
    !valid_icon(&bundle.join("Contents/Resources").join(filename))
}

fn valid_bundle_icon(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Some(path) = path.to_str() else {
        return false;
    };
    let path = NSString::from_str(path);
    NSImage::initWithContentsOfFile(NSImage::alloc(), &path).is_some_and(|image| image.isValid())
}

pub(crate) fn brand_image() -> Option<objc2::rc::Retained<NSImage>> {
    let data = NSData::with_bytes(BRAND_SVG);
    NSImage::initWithData(NSImage::alloc(), &data).filter(|image| image.isValid())
}

/// 在 GPUI 主线程启动回调中调用。有效的正式包图标由 macOS 自行加载。
pub(crate) fn install_if_needed() -> bool {
    let Some(main_thread) = MainThreadMarker::new() else {
        tracing::warn!(operation = "application_icon", "图标设置必须在主线程执行");
        return false;
    };
    let bundle = NSBundle::mainBundle();
    let bundle_path = PathBuf::from(bundle.bundlePath().to_string());
    let icon_key = NSString::from_str("CFBundleIconFile");
    let icon_name = bundle
        .objectForInfoDictionaryKey(&icon_key)
        .and_then(|value| value.downcast::<NSString>().ok())
        .map(|value| value.to_string());
    if !should_install_icon(&bundle_path, icon_name.as_deref(), valid_bundle_icon) {
        return false;
    }
    let Some(image) = brand_image() else {
        tracing::warn!(operation = "application_icon", "无法解码内嵌应用图标");
        return false;
    };
    let app = NSApplication::sharedApplication(main_thread);
    // AppKit 已收到有效的非空图像，调用在主线程执行。
    unsafe { app.setApplicationIconImage(Some(&image)) };
    true
}
