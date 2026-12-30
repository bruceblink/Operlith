<p align="center">
  <img src="scripts/icons/operlith.svg" width="112" alt="Operlith" />
</p>

<h1 align="center">Operlith</h1>

<p align="center">
  <strong>基于 Rust 和 GPUI 的本地开发者工作站</strong>
</p>

<p align="center">
  <a href="https://github.com/bruceblink/Operlith/releases">下载安装</a> ·
  <a href="#快速开始">快速开始</a> ·
  <a href="#核心工作台">核心工作台</a> ·
  <a href="docs/README.md">文档</a>
</p>

## 产品概览

Operlith 提供数据库、Git、SSH、API、消息系统、云存储、容器和系统诊断工作区。各工具共用原生桌面导航、主题和操作反馈。设置入口位于左下角。macOS 和 Windows 提供剪贴板工具，采集默认关闭。

应用标识为 `app.likanug.operlith`。连接配置与凭据保存在本机，程序不会自动迁移旧版本数据。外部调用和数据出站默认关闭。人类可以独立使用现有工具，AI 接入能力须通过单独的授权和安全验收。

长期方向以个人实际需求完善已有工作台。优先可靠性、性能、原生体验、凭据和数据安全、稳定发布与持续维护。保持 GPUI 和独立的产品、数据及发布边界，不主动扩展为通用资源查询或 Agent 平台。详见 [产品收敛与长期维护规划](docs/13-product-maintenance-roadmap.md)。

## 核心工作台

| 工作台 | 主要操作 |
|---|---|
| 数据库 | 连接 MySQL、PostgreSQL、SQLite、Redis 和 MongoDB，浏览对象、查询和查看结果。按驱动能力编辑、导入导出或同步数据。生产连接启用只读保护。 |
| Git | 浏览仓库和差异，暂存、撤回、提交，处理分支、冲突与远端操作。写操作使用系统 Git 和已有认证配置。 |
| SSH / SFTP | 使用系统 OpenSSH 连接主机，打开终端、浏览远端文件并查看传输结果。生产连接限制 SFTP 写入。 |
| API | 管理请求集合和环境，发送请求并查看响应。 |
| Kafka / MQTT | 浏览连接与资源，查看消息和运行状态。 |
| 云存储 | 按配置的 Bucket 浏览腾讯云 COS 和阿里云 OSS 对象，预览、上传、下载和管理传输。生产模式限制写入。 |
| 容器 | 查看容器资源、日志和操作结果。 |
| 系统监控 | 查看系统资源趋势和进程详情。可用指标取决于操作系统及权限。 |
| 剪贴板 | 主动启用后在本机加密保存历史，支持搜索、复制和清理。 |

## 快速开始

### 安装

从 [Releases](https://github.com/bruceblink/Operlith/releases) 选择对应平台的安装包。支持 macOS 12+（Apple Silicon）、Windows 10/11 x64 和 Linux x86_64。安装包和校验文件以对应版本的发布页面为准。

当前源码版本为 `0.12.0`，正在准备发布。最新正式版本为 [v0.11.0](https://github.com/bruceblink/Operlith/releases/tag/v0.11.0)。本版使用独立的 Operlith 安装标识、数据目录和系统凭据名称。旧 Ramag 数据和凭据不会自动迁移。

在“设置 → 关于”检查更新。下载后核对 SHA-256，再由用户确认安装。Git 和 SSH 功能需要系统安装 Git 与 OpenSSH。

### 从源码运行

安装 Git、rustup 和平台开发工具。macOS 需要 Xcode Command Line Tools。Windows 需要 Visual Studio 18 2026 的 C++ 开发组件、Windows SDK 和 CMake。Linux 需要桌面开发库与可用的 Secret Service。详细环境要求见[开发入门指南](docs/03-development-guide.md)。

```bash
git clone https://github.com/bruceblink/Operlith.git
cd Operlith
cargo run --locked -p operlith-bin --bin operlith
```

Windows 在当前 PowerShell 中先加载编译环境。

```powershell
. .\scripts\windows\enable-msvc-toolchain.ps1
cargo run --locked -p operlith-bin --bin operlith
```

Linux 或 WSL 缺少登录会话时，可按开发入门指南配置 Secret Service 和 D-Bus。已有数据库缺少对应主密钥时，程序会停止启动以保护数据。请恢复原凭据。

## 数据与安全

连接密码和敏感配置使用本机主密钥加密。主密钥保存在操作系统凭据服务中。剪贴板历史与媒体在本机加密保存，采集需要主动启用。

生产连接的只读保护适用于对应工具的受控写入入口。SSH 终端命令的权限由远端账户和服务器策略决定。卸载不会自动删除用户数据和系统凭据。清理前请确认数据已不再需要。

## 开发与验证

```bash
cargo fmt-check
cargo check-all
cargo clippy-all
cargo test-all
```

外部服务测试需要隔离的测试环境。缺少测试配置时，部分集成测试会跳过。使用 `make db-test` 前请阅读[开发入门指南](docs/03-development-guide.md)。清理命令会删除专用容器、数据卷和凭据。

项目使用 Rust Cargo workspace。桌面入口负责装配工具，`operlith-ui` 提供共享界面，`operlith-tool-*` 提供工具工作区，`operlith-infra-*` 提供基础设施适配。依赖和接口见[架构说明](docs/02-architecture.md)。

## 文档与反馈

- [主线设计与开发计划](docs/01-development-plan.md)
- [文档索引](docs/README.md)
- [版本变更记录](CHANGELOG.md)
- [贡献指南](CONTRIBUTING.md)
- [安全策略](SECURITY.md)
- [社区行为准则](CODE_OF_CONDUCT.md)

提交 [Issue](https://github.com/bruceblink/Operlith/issues) 时，请附上系统版本、操作步骤和脱敏日志。

## License

[GNU General Public License v3.0 only](https://www.gnu.org/licenses/gpl-3.0.html)

系统采集模块包含 [System Pulse](https://github.com/eas4ai/system-pulse) 的代码，保留 [GPL-3.0-or-later](crates/operlith-infra-system/COPYING) 与[来源和修改记录](crates/operlith-infra-system/SOURCE.md)。可选 Windows 温度模块的 PawnIO 组件保留其 LGPL 许可证及对应源码。
