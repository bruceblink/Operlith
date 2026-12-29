# 工作台数据路径增量验收

本记录对应[主计划任务节点表](../../01-development-plan.md#任务节点表)中的 10、11。任务 34 仍须在合流候选上核对数据与写入路径。下列结果只适用于注明的候选和环境。

## 10 SFTP 写入能力与未知结果

本地 Rust 基线为 `ff8106ac`。macOS ARM64 使用 Rust 1.100.1。执行时容器视图有并行改动，SFTP、应用层、领域层和 SSH 驱动源码与基线一致。

| 检查 | 结果与范围 |
| --- | --- |
| `cargo test --locked -p operlith-tool-ssh --lib stale_sftp_menu_write_actions_do_not_open_dialogs_after_capability_loss -- --test-threads=1` | 1 项通过。GPUI 离屏测试在能力失效后调用旧动作，改名和删除均不打开弹窗，并显示提示。 |
| `cargo test --locked -p operlith-app --lib unknown_upload_requires_readback_before_retry_or_removal -- --test-threads=1` | 1 项通过。结果未知时先回读。匹配时禁止重复上传，内容不同时保留记录并允许用户决定重试。 |
| `python3 scripts/ssh-test/recovery-test.py` | 本地真实 OpenSSH 断线、独立回读和确认重试通过 1 项，耗时 26.53 秒。使用 GPUI 离屏交互。 |

本机 Docker Desktop 上的 Docker Engine 29.10.1 使用 Unix socket。Compose 创建随机专属项目，设置 `restart: unless-stopped`，后台启动并等待健康。镜像由 `debian:12-slim` 和 Debian 软件包构建。服务绑定回环随机端口。清理后专属容器、网络和卷均为零，专属镜像已移除。未执行全局清理。

运行使用独立临时 HOME、Docker 配置、测试密钥和 known_hosts。SSH 包装器禁用用户配置并启用严格主机校验。未读取或修改用户 SSH 文件。历史 known_hosts 丢失仍未恢复，见[事故记录](../2026-10-06-ui-integration-test-report.md#ssh-清理事故与恢复状态)。

离屏测试直接调用旧动作，真实服务测试核对断线恢复与写入回读。尚未在隔离原生窗口核对菜单打开后能力变化、点击旧菜单和焦点反馈。任务 10 仍待该路径及受影响平台复核。

## 11 PostgreSQL JOIN 正式入口复验

隔离副本基线为 `b778c1f3`。通过 Git archive 建立 macOS ARM64 副本，使用 Rust 1.100.1、离线 Cargo 和最多 4 个构建任务。副本仅修改测试配置组装，为非回环测试主机启用 TLS 和 `TlsVerify::Full`。生产代码未变更。主工作区基线为 `b1a8528d`，迁入测试变更后，测试文件 SHA256 与隔离副本一致。

主工作区使用离线依赖运行 `cargo test --locked -p operlith-tool-dbclient --lib postgres_config_requires_verified_tls_for_non_loopback_hosts -- --test-threads=1`，纯配置测试 1 项通过。此项未连接数据库。

| 检查 | 结果与范围 |
| --- | --- |
| 纯配置回归 | 保留原 `tls=false` 时非回环断言失败。启用完整校验后 1 项通过。回环和非回环均使用合成主机名或地址。 |
| `cargo test --locked -p operlith-tool-dbclient --lib postgres_join -- --test-threads=1` | 3 项通过，1 项真实数据库测试默认忽略。 |
| `cargo test --locked -p operlith-tool-dbclient --lib join_menu -- --test-threads=1` | 1 项 GPUI 离屏测试通过。 |
| 原有真实外键测试 | 获授权的专属 PostgreSQL 19 非池化连接使用 TLS 1.3，校验证书和主机名。真实 SQLx 查询与 GPUI 离屏编辑操作联合测试通过 1 项。运行前后匹配的隔离 Schema 数均为零。 |
| 文件格式 | 副本测试文件的 Rust 格式检查通过。 |

真实测试覆盖单列、复合、多关系、无外键、切换 Schema、选择、撤销及刷新。结果来自真实数据库与 GPUI 离屏测试，没有启动原生窗口。macOS ARM64 正式入口的人工交互仍待验收。其他平台及 MySQL 扩展需按主计划条件分别验证。

### 主工作区复跑

| 检查 | 结果与范围 |
| --- | --- |
| 纯配置、`postgres_join`、`join_menu` | 分别通过 1 项、3 项、1 项。`postgres_join` 中真实数据库测试默认忽略 1 项。 |
| 真实外键测试 | 直接运行主工作区 Cargo 编译的测试二进制，用 `--ignored` 显式启用 `postgres_join_completion_uses_real_foreign_keys_and_editor_actions`。专属 PostgreSQL 19 的 SQLx 查询与 GPUI 离屏编辑操作联合测试 1 项通过。运行前后连接器核对的匹配 Schema 数均为零。 |
| 数据库客户端 | `cargo test --locked -p operlith-tool-dbclient --lib` 通过 461 项，3 项忽略。 |
| 全工作区 | `cargo test-all` 通过 3,287 项，0 项失败，47 项忽略。定向测试与全工作区测试有重叠。 |
| 检查与构建 | `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all`、`cargo build --workspace --locked` 均通过。Debug 链接器出现 `__eh_frame` 大小提示，构建退出码为 0。 |

## 汇合边界

任务 10、11 的本地证据分别保留。任务 34 需要在实际合流候选上核对权限、取消、未知结果和独立回读。当前记录不表示整阶段、所有平台或 CI 已通过。
