//! 在主线程检查 AppKit 图标，不激活应用或打开窗口。

#[cfg(target_os = "macos")]
#[path = "../src/macos_app_icon.rs"]
mod macos_app_icon;

#[cfg(target_os = "macos")]
fn sample_colors(image: &objc2_app_kit::NSImage) -> Result<[[f64; 4]; 4], &'static str> {
    use objc2::AnyThread;
    use objc2_app_kit::{NSBitmapImageRep, NSColorSpace};

    let tiff = image.TIFFRepresentation().ok_or("图标应能渲染为 TIFF")?;
    let bitmap = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &tiff)
        .ok_or("TIFF 应能解码为位图")?;
    let width = bitmap.pixelsWide();
    let height = bitmap.pixelsHigh();
    assert!(width > 0 && height > 0);
    let space = NSColorSpace::sRGBColorSpace();
    let sample = |x, y| -> Result<[f64; 4], &'static str> {
        let color = bitmap
            .colorAtX_y(x * width / 1024, y * height / 1024)
            .and_then(|color| color.colorUsingColorSpace(&space))
            .ok_or("采样颜色应可转换为 sRGB")?;
        Ok([
            color.redComponent(),
            color.greenComponent(),
            color.blueComponent(),
            color.alphaComponent(),
        ])
    };
    Ok([
        sample(0, 0)?,
        sample(500, 500)?,
        sample(290, 512)?,
        sample(734, 512)?,
    ])
}

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use std::path::Path;

    assert!(macos_app_icon::should_install_icon(
        Path::new("/tmp/debug"),
        None,
        |_| false
    ));
    assert!(macos_app_icon::should_install_icon(
        Path::new("/tmp/Operlith.app"),
        None,
        |_| false
    ));
    assert!(macos_app_icon::should_install_icon(
        Path::new("/tmp/Operlith.app"),
        Some("operlith"),
        |_| false
    ));
    assert!(!macos_app_icon::should_install_icon(
        Path::new("/tmp/Operlith.app"),
        Some("operlith"),
        |path| path == Path::new("/tmp/Operlith.app/Contents/Resources/operlith.icns")
    ));
    assert!(!macos_app_icon::should_install_icon(
        Path::new("/tmp/Operlith.app"),
        Some("operlith.icns"),
        |path| path == Path::new("/tmp/Operlith.app/Contents/Resources/operlith.icns")
    ));
    assert!(macos_app_icon::should_install_icon(
        Path::new("/tmp/Operlith.app"),
        Some("../other"),
        |_| true
    ));

    let main_thread = MainThreadMarker::new().ok_or("测试必须在主线程运行")?;
    let app = NSApplication::sharedApplication(main_thread);
    let original = app.applicationIconImage();
    let brand = macos_app_icon::brand_image().ok_or("AppKit 必须能解码品牌 SVG")?;
    assert!(brand.isValid());
    assert_eq!(brand.size().width, 1024.0);
    assert_eq!(brand.size().height, 1024.0);
    assert!(macos_app_icon::install_if_needed(), "裸启动必须设置图标");
    let installed = app.applicationIconImage().ok_or("必须设置应用图标")?;
    assert!(installed.isValid());
    let [corner, background, light, green] = sample_colors(&installed)?;
    assert!(corner[3] < 0.1, "图标边角应透明");
    assert!(background[0] < 0.3 && background[1] < 0.4 && background[2] < 0.4);
    assert!(light[..3].iter().all(|channel| *channel > 0.8));
    assert!(green[1] > 0.7 && green[2] > 0.6 && green[1] - green[0] > 0.12);
    if let Some(original) = original {
        // 恢复本测试进程原有图标，不激活应用。
        unsafe { app.setApplicationIconImage(Some(&original)) };
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() {}
