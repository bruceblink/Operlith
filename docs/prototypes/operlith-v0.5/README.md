# Operlith 历史交互原型

[PR #127 单文件原型](Operlith-V0.5-Interactive.html)可离线打开，包含内嵌 CSS 和 JavaScript。它保留此前的设计探索，供查阅历史决策。原型使用合成数据，不访问真实数据库、文件、网络或凭据。

原版 GPUI 桌面工作台是当前开发基线。运行正式入口使用 `cargo run --locked -p operlith-bin --bin operlith`。开发顺序见[主线开发计划](../../01-development-plan.md)，现行界面说明见[原生桌面产品设计](../../10-vnext-product-design.md)。

## 历史检查

2026 年 12 月 26 日在 macOS ARM64 使用 Playwright 1.66.1 和 Chrome 159.0.8154.113 复验。工作流脚本通过 109 项检查，竖屏脚本通过 614 项检查，覆盖 140 个页面状态。控件命中通过 16 项检查。两种主题的 14 组指定颜色对比最低为 4.86:1。工作流和竖屏脚本均未记录 JavaScript 错误或 HTTP(S) 请求。

这些记录只覆盖当时的浏览器模拟。原生窗口和真实业务的验收证据见[用例盘点](../../11-v0-tool-inventory.md)。
