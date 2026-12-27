# Operlith Facet 图标

双色 Facet 标志用于 Operlith 的原生工作台和应用图标。

- `operlith-mark-dark.svg` 提供深色背景使用的双色切面，用于原生工作台页眉。
- `operlith-mark-light.svg` 提供浅色背景使用的切面颜色。
- `operlith.svg` 在深青色背景上放置同一标志，用于 macOS、Linux 和 Windows 应用图标。
- `operlith.ico` 包含 Windows 使用的七种尺寸。

修改应用图标后，在 macOS 运行 `python3 scripts/icons/build-ico.py` 从 SVG 生成 ICO。运行 `python3 scripts/icons/check-icons.py` 检查图形、颜色和 ICO 尺寸。macOS 打包脚本从同一 SVG 生成 ICNS。
