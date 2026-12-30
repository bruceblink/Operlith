# 工作台数据路径增量验收

本记录对应[主计划任务节点表](../../01-development-plan.md#任务节点表)中的 10、11、12、13、20、21、22、23、24、25、26、27。任务 34 仍须在合流候选上核对数据与写入路径。下列结果只适用于注明的候选和环境。

## 10 SFTP 写入能力与未知结果

本地 Rust 基线为 `ff8106ac`。macOS ARM64 使用 Rust 1.100.1。执行时容器视图有并行改动，SFTP、应用层、领域层和 SSH 驱动源码与基线一致。

| 检查 | 结果与范围 |
| --- | --- |
| `cargo test --locked -p operlith-tool-ssh --lib stale_sftp_menu_write_actions_do_not_open_dialogs_after_capability_loss -- --test-threads=1` | 1 项通过。GPUI 离屏测试在能力失效后调用旧动作，改名和删除均不打开弹窗，并显示提示。 |
| `cargo test --locked -p operlith-app --lib unknown_upload_requires_readback_before_retry_or_removal -- --test-threads=1` | 1 项通过。结果未知时先回读。匹配时禁止重复上传，内容不同时保留记录并允许用户决定重试。 |
| `python3 scripts/ssh-test/recovery-test.py` | 本地真实 OpenSSH 断线、独立回读和确认重试通过 1 项，耗时 26.53 秒。使用 GPUI 离屏交互。 |

本机 Docker Desktop 上的 Docker Engine 29.10.1 使用 Unix socket。Compose 创建随机专属项目，设置 `restart: unless-stopped`，后台启动并等待健康。镜像由 `debian:12-slim` 和 Debian 软件包构建。服务绑定回环随机端口。清理后专属容器、网络和卷均为零，专属镜像已移除。未执行全局清理。

运行使用独立临时 HOME、Docker 配置、测试密钥和 known_hosts。SSH 包装器禁用用户配置并启用严格主机校验。未读取或修改用户 SSH 文件。历史 known_hosts 丢失仍未恢复，见[事故记录](../2026-10-06-ui-integration-test-report.md#ssh-清理事故与恢复状态)。

当时离屏测试直接调用旧动作，真实服务测试核对断线恢复与写入回读。菜单打开后能力变化、点击旧菜单和焦点反馈当时仍待复核。后续本机复验见下节。

### 主工作区菜单复验（任务 10）

2026-12-30，父提交为 `2c56a6ce`，候选代码树为 `96f7ba4caf7c70f66d7a0909a3c07fba25f2661d`。本项只修改测试。macOS ARM64 使用 Rust stable 1.101.0。

GPUI 离屏通过目录行右键打开菜单。正常改名和删除分别打开对应对话框。模拟 UI 写能力失效后，重绘关闭旧菜单。点击旧坐标不打开写对话框。重新打开菜单时仅有查看和下载。受控驱动的写入次数为 0，刷新按钮可接收键盘焦点。原直接回调的拒绝文案测试仍保留。

自定义菜单没有可用的文字快照。测试按 `MenuItem` 角色和位置定位，并核对实际打开的对话框类型。能力变化只在 UI 中模拟，未更改服务器权限。

本机 Docker Desktop Engine 29.10.1 使用 Debian 12 slim 构建 OpenSSH 9.2。服务绑定 `127.0.0.1:62175` 并通过健康检查。测试使用独立 HOME、临时密钥和严格主机校验。两个真实测试均通过，合计 26.91 秒。菜单拒绝用例通过独立连接逐次回读，目录清单及目标、对照文件内容保持不变。断线恢复用例先回读，再确认重试。重试后目标为新内容，对照文件不变。专属镜像、服务、网络和卷均已清理。

复现时先核对编译器，再运行仓库隔离脚本。输出必须实际运行 2 项且 2 项通过。零用例不算通过。

```sh
rustup run stable rustc -Vv
python3 -B scripts/ssh-test/recovery-test.py run -- cargo test --offline --locked \
  -p operlith-tool-ssh --lib -- --ignored --exact --test-threads=1 \
  views::render_test::sftp_recovery_tests::real_sftp_menu_rechecks_write_capability \
  views::render_test::sftp_recovery_tests::real_sftp_error_details_and_confirmed_retry
```

未知上传结果的应用层定向测试 `unknown_upload_requires_readback_before_retry_or_removal` 另有 1 项通过。主仓 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all`、`cargo build --workspace --locked` 和 `cargo test-all` 均通过。全仓 122 组，3,478 项通过、0 项失败、59 项忽略。SSH 包 110 项通过、0 项失败、3 项忽略。Apple 链接器 `__eh_frame` 与 block 0.1.6 兼容性提示仍在。

真实服务与 GPUI 离屏证据不证明原生窗口或物理输入。其他平台仍需分别复验。本次未检查或更改用户的 SSH 文件，历史事故见上文。

## 10 SFTP 服务端权限变化专项

2026-12-30，父提交 `44e3e392`，受测源码树 `13aa3358ad9efdc61c37a3e998b796aa7d10a0c2`。使用 macOS ARM64、Rust stable 1.101.0、Docker Desktop Engine 29.10.1 和 Compose 5.8.1。专属 Linux ARM64 服务运行 OpenSSH 9.2。

GPUI 离屏在目录行打开右键菜单后，测试通过本轮测试账号将专属目录权限改为 `0555`。独立检查确认可读且不可写。测试点击旧删除入口并确认。真实驱动返回 `Forbidden` 分类，驱动详情包含“权限不足”。同一工作区结束忙碌状态并新增通知。测试核对通知实体出现，未读取通知全文。

独立直连回读目录清单与目标、对照文件内容，确认均未改变。恢复 `0755` 后，测试重新打开菜单并明确确认删除。拒绝和成功各发生一次。视图刷新后目标消失，对照文件仍在。

归档精确测试通过 1 项，耗时 0.94 秒。首次运行缺少私有 Compose 插件，后续一次测试观察受通知字段被渲染即时取走影响。修正验收环境和观察方式后通过。

主工作区精确测试通过 1 项，耗时 0.99 秒。服务报告 `OpenSSH_9.2`，绑定回环端口 58103。镜像 ID 为 `sha256:bb67f22f49b5b5a9dbe09dcee542c38afe6c9256cff49bf547986faf1a688833`。构建基于已缓存的 Debian 12 slim，安装时访问 Debian 软件源。应用测试只连接本机回环。

专属容器、网络、卷、镜像和临时目录均已清理。Compose 清理时提示 jobs 扩展未就绪。本轮未创建 jobs，已核对项目运行资源清零。SSH 工具包 110 项通过、0 项失败、4 项忽略。格式、日志和尺寸检查、全目标编译、严格 Clippy 与锁定构建通过。全仓 `cargo test-all` 共 127 组，3,490 项通过、0 项失败、86 项忽略。真实服务测试单独执行。

### 复现条件与命令

使用仓库 SSH 测试包装器准备专属 OpenSSH 服务。协调程序须核对本机 Docker Unix socket、独占资源及回环端口。使用私有 HOME、Docker 配置、临时密钥和严格主机校验，不读取用户 SSH 文件。仅对本轮专属目录变更权限。结束后核对专属容器、网络、卷及临时配置均已清理。

在上述隔离环境中运行精确测试。测试必须实际运行 1 项且 1 项通过。

```sh
rustup run stable rustc -Vv
cargo +stable test --offline --locked -p operlith-tool-ssh --lib \
  views::render_test::sftp_recovery_tests::permission_live_tests::real_sftp_server_permission_change \
  -- --ignored --exact --test-threads=1
```

本项使用真实服务端目录权限和 GPUI 离屏交互。原生窗口和实际键鼠操作、其他平台仍待验收。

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

### PostgreSQL 复测（任务 11）

2026-12-30，父提交为 `d56584d8`，候选代码树为 `54901322d50914ddf022cc63e8bbf13d19afcdd6`。macOS ARM64 使用 Rust stable 1.101.0。本次仅修改查询页测试。

与任务 12 使用同一候选版本。PostgreSQL 19 真实外键 JOIN 与 GPUI 离屏编辑器操作通过，耗时 9.589 秒。使用获授权的 Neon Free 测试分支，SQLx 非池化直连并执行 TLS 完整校验。测试前后相关临时 Schema 均为 0。正式原生窗口和物理输入仍待验收。任务 14 的前置尚未通过。

## 12 查询页取消专项

测试在同一正式 `QueryTab` 中运行、取消并再次运行。测试观察层分别核对当前请求标识、取消回执和驱动实际结束。焦点、草稿、逻辑连接与 Schema 保留，取消后新增通知。测试未逐字核对通知。随后执行 `SELECT 42` 并核对结果。测试不能证明连接池复用了同一物理连接。

SQLite 使用临时库，精确测试连续 3 次通过，驱动结果为 `Cancelled`。PostgreSQL 的 SQLSTATE `57014` 由驱动映射为明确的取消消息，测试核对该消息。MySQL 只接受明确的中断结果或 `SLEEP` 返回 1。MySQL 和 PostgreSQL 用例缺少测试配置时会明确失败。

MySQL 使用 Docker Desktop Engine 29.10.1 和现有 `mysql:8.4` 镜像，实际版本为 8.4.13。独立项目绑定 `127.0.0.1:62974`，健康检查通过，并实际执行 `SELECT 42`。服务、网络和卷已清理。查询页用例耗时 0.257 秒。PostgreSQL 19 使用上述授权测试分支的 SQLx 非池化直连和 TLS 完整校验，查询页用例耗时 5.308 秒。以上时间仅为本轮观测。

### 复现命令

先核对编译器并编译测试。记下 Cargo 输出的测试二进制绝对路径。网络测试须通过安全方式提供专属测试配置。MySQL 仅允许回环地址。PostgreSQL 使用获授权的非池化测试连接及完整 TLS 校验。不要输出配置值。

PostgreSQL 配置前缀为 `OPERLITH_TEST_POSTGRES_`，MySQL 配置前缀为 `OPERLITH_TEST_MYSQL_`。两者均需 `HOST`、`PORT`、`USER`、`PASSWORD`、`DB` 五个后缀。

```sh
rustup run stable rustc -Vv
cargo +stable test --offline --locked -p operlith-tool-dbclient --lib --no-run
```

将 `TEST_BIN` 设为上述同一测试二进制的路径。SQLite 不使用 `--ignored`。MySQL 和 PostgreSQL 使用 `--ignored` 显式运行。每次须实际运行 1 项且 1 项通过。

```sh
"$TEST_BIN" views::query_tab::tests::count_cancellation_tests::cancel_live_tests::sqlite_cancel_then_run_same_tab --exact --test-threads=1
"$TEST_BIN" views::query_tab::tests::count_cancellation_tests::cancel_live_tests::mysql_cancel_then_run_same_tab --exact --ignored --test-threads=1
"$TEST_BIN" views::query_tab::tests::count_cancellation_tests::cancel_live_tests::postgres_cancel_then_run_same_tab --exact --ignored --test-threads=1
"$TEST_BIN" views::query_tab::tests::join_completion_tests::postgres_join_completion_uses_real_foreign_keys_and_editor_actions --exact --ignored --test-threads=1
```

只有 JOIN 用例创建和清理两份临时 Schema。三个取消用例只在目标执行查询和中断。

主仓格式、尺寸、日志、全目标检查、严格 Clippy、锁定工作区构建和 `cargo test-all` 均通过。全仓 122 组，3,479 项通过、0 项失败、61 项忽略。数据库客户端 462 项通过、0 项失败、5 项忽略。SQL 计划定向 17 项通过，JOIN 定向 6 项通过、1 项忽略，SQLite 驱动取消 4 项通过。定向与全仓数量有重叠，不相加。

本次只验任务 12 的取消路径和任务 11 的 GPUI 离屏复测。正式原生窗口、物理输入和完整 `DB-RED-05` 矩阵仍待验收。任务 14 的前置尚未通过。

## 12 SQLite 计划失败专项

2026-12-30，父提交 `d3c61f18`，受测源码树 `b3f9d08befe3c9220fb95a7bf6db0ac3c794a091`。使用 macOS ARM64、Rust stable 1.101.0 和真实 SQLite 临时库。

GPUI 离屏点击运行，主查询返回两条已知记录。测试聚焦编辑器后派发正式 `ExplainQuery` Action，核对计划来源 SQL 和 Schema。随后输入缺列查询，再次生成计划。SQLite 返回错误，主结果及其来源、标签、连接、`main` 和当前草稿均保留。恢复有效 SQL 后，计划显示索引 `idx_value`。独立的 `SqliteDriver` 实例回读三行合成数据，确认内容未变。两个驱动池均已释放，临时库已清理。

主工作区精确测试 1 项通过，耗时 0.19 秒。数据库工具包 466 项通过、0 项失败、6 项忽略。格式、尺寸和日志检查、全目标检查、严格 Clippy、锁定构建及相关包检查通过。全仓 `cargo test-all` 共 127 组，3,490 项通过、0 项失败、85 项忽略。定向与全仓数量有重叠。

```sh
rustup run stable rustc -Vv
cargo +stable test --offline --locked -p operlith-tool-dbclient --lib \
  views::query_tab::tests::explain_tests::sqlite_plan_error_preserves_query_context_and_recovers \
  -- --exact --test-threads=1
```

本项使用 GPUI 离屏操作和 Action 派发。当时 MySQL 和 PostgreSQL 的相同计划失败情境仍待验收。MySQL 后续结果见[计划失败专项](#12-mysql-计划失败专项)。本项不代表完整 `DB-RED-05` 矩阵通过。

## 12 MySQL 计划失败专项

2026-12-30，父提交 `9406365d`，受测 Rust 源码树 `44f990680e625f1c1c9292762573413b1e3e1ddd`。使用 macOS ARM64、Rust stable 1.101.0 和本机 Docker Desktop。

专属 Compose 服务使用本机缓存的 `mysql:8.4`，镜像 ID 为 `sha256:40cbe63f35f4ebcf8261d4bf3eceabce8a7d0043fef38b36315206a0c91a60ea`。实际版本为 8.4.13。每轮创建独占数据库、普通测试账号和命名卷。宿主端口只绑定回环地址。测试不访问外部数据库。

GPUI 离屏点击运行，主查询返回两条已知记录。测试聚焦编辑器后派发正式 `ExplainQuery` Action，核对计划来源 SQL、实际数据库 Schema 和索引。随后输入缺列查询并生成计划。真实 MySQL 返回“字段不存在”，主结果及其来源、标题、连接、Schema 和当前草稿均保留。恢复有效 SQL 后，计划再次显示 `idx_value`。独立的 `MysqlDriver` 实例回读三行合成数据，确认内容未变。两个驱动池均已释放。

归档首轮使用专属内部 bridge。容器内普通账号执行 `SELECT 42` 成功，宿主驱动连接池等待超时，未执行计划断言。后续使用普通专属 bridge，并在测试前核对宿主回环 MySQL 握手。该轮归档精确测试通过 1 项，耗时 0.22 秒，回环端口为 59256。专属容器、网络和卷均已清理。

主工作区精确测试通过 1 项，耗时 0.22 秒，回环端口为 59609。使用同一缓存镜像。容器内普通账号查询、宿主握手和真实驱动查询均通过。专属容器、网络和卷已清理，协调程序退出码为 0。数据库工具包 466 项通过、0 项失败、7 项忽略。格式、尺寸、日志、全目标检查、严格 Clippy 和锁定构建通过。全仓 `cargo test-all` 共 127 组，3,490 项通过、0 项失败、87 项忽略。真实服务测试单独执行，定向与全仓数量有重叠。

### 复现条件与命令

先核对本机缓存镜像和 Docker Unix socket。仅使用本轮独占 Compose 项目、随机回环端口、专属数据库和普通账号。核对容器健康、普通账号查询及宿主握手后再运行测试。运行结束后核对资源归属并清理。

测试需通过安全方式提供 `OPERLITH_TEST_MYSQL_EXPLAIN_ID`、`OPERLITH_TEST_MYSQL_EXPLAIN_PORT` 和 `OPERLITH_TEST_MYSQL_EXPLAIN_PASSWORD`。专属空库名称为 `operlith_explain_<ID>`，普通测试账号为 `operlith_test`。仅在隔离服务中提供凭据变量，不记录实际值。

```sh
rustup run stable rustc -Vv
cargo +stable test --offline --locked -p operlith-tool-dbclient --lib \
  views::query_tab::mysql_explain_live_tests::mysql_plan_error_preserves_query_context_and_recovers \
  -- --ignored --exact --test-threads=1
```

测试须实际运行 1 项且通过 1 项。本项使用 GPUI 离屏操作和 Action 派发。原生窗口和实际键鼠操作、PostgreSQL 的相同计划失败情境及完整 `DB-RED-05` 矩阵仍待验收。

## 13 事务、DDL 与迁移专项

2026-12-30，父提交为 `97316bdb`，代码树为 `90241ae9d0d0a2ea17a94ed139ab2bc03c00ae32`。macOS ARM64 使用 Rust stable 1.101.0。修复仅涉及 PostgreSQL 集成测试配置。

原主入口读取 `OPERLITH_TEST_PG_TLS=verify-full`，另外 6 个入口未使用该选项。迁移入口的合成测试先复现失败。7 个入口现共用配置解析。纯配置测试覆盖完整校验、未设置 TLS、缺数据库、非法值和空值。保留原有可选配置与 SQL。

PostgreSQL 19 使用获授权的 Neon Free 测试分支，SQLx 非池化直连并执行 TLS 完整校验。5 项均实际通过。每轮前后相关测试对象数均为 0。MySQL 8.4.13 使用 Docker Desktop Engine 29.10.1。4 个隔离 Compose 项目依次运行，健康检查和 `SELECT 42` 均通过。每轮结束表数为 0，专属服务、网络和卷均已清理。

| 测试目标 | PostgreSQL 19 | MySQL 8.4.13 |
| --- | --- | --- |
| `integration` | 手动事务提交与回滚 | 手动事务提交与回滚，回环端口 50505 |
| `transaction_savepoints` | 保存点回滚与释放 | 保存点、事务批次 DDL 拒绝，回环端口 50639 |
| `migration_replay` | 迁移后字段、索引和外键，失败迁移回滚 | 迁移并回读，回环端口 50883 |
| `result_editor_dml` | 独立连接编辑回读 | 编辑回读，回环端口 51005 |

每个引擎 5 项通过。实际网络测试均显式选择用例并核对执行，未将跳过记为通过。首次额外汇总缺少计数，已重建资源完成复跑。这里只记录完整复跑。默认缺少配置时，部分测试可能提前返回。普通全仓测试成功不能证明真实服务通过。

SQLite 事务筛选 4 项、迁移回归 2 项通过。数据库客户端事务 9 项、DDL 18 项、迁移 37 项定向测试通过。这些测试范围有交叉，不相加。

同一候选将结果编辑用例的两条建表准备语句移入独立函数。SQL 和执行顺序保持不变。`scripts/db-test/sqlite_workload.py` 生成并验证 10,000 和 100,000 行、22 列临时数据。生成器 3 项单测和真实驱动的 `fixed_workload_pages_and_budget` 1 项通过。测试核对两页记录和预算截断后仍可查询。前后文件 SHA-256 不变，临时库已清理。此结果仅作定向证据，不代表 UI 或性能整体通过。

主仓 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all`、`cargo build --workspace --locked` 和 `cargo test-all` 均通过。全仓 122 组，3,480 项通过、0 项失败、61 项忽略。既有 Apple 链接器与 block 0.1.6 提示仍在。

运行中的手动事务查询或分页统计没有独立取消句柄。界面提示无法取消，须等待结果后再提交或回滚。该提示尚未在原生实窗验证。完整冲突与迁移交互及跨平台验收仍待完成。现有证据不足以判定任务 13 整体通过。

## 20 系统进程权限专项

2026-12-30，主仓候选父提交为 `e70b1d7b`，源码树为 `f78907a9724f4abdcdee92617003b3d12f4a20b9`。使用 macOS 27.2.1 ARM64 和 Rust stable 1.101.0。

父测试创建并持有专属 `/bin/sleep` 子进程。沙箱辅助进程先核对自己的父进程、目标父进程、PID、启动时间和名称。辅助进程对该目标发送 TERM 和 KILL，系统均返回 `EPERM`。生产发送函数均识别为 `PermissionDenied`。父测试确认目标仍在运行，再通过持有的 Child 终止并等待回收。父测试和辅助测试各通过 1 项，父测试耗时 0.02 秒。

`sandbox-exec` 只限制辅助进程发送信号。测试不修改系统策略，不提权，不操作用户进程。GPUI 离屏定向测试 2 项通过，核对身份、退出后的详情清选，以及确认后只结束选中目标。基础系统包常规测试 124 项通过、0 项失败、1 项忽略。

### 复现命令

仅在 macOS 执行以下精确实测。测试会创建并回收自己的进程。缺少系统沙箱或无法确认目标身份时，测试应失败。

```sh
rustup run stable rustc -Vv
cargo +stable test --offline --locked -p operlith-infra-system --lib \
  process_control::macos::permission_tests::sandbox_denies_owned_signal_without_exit \
  -- --ignored --exact --test-threads=1 --nocapture
cargo +stable test --offline --locked -p operlith-tool-system --lib \
  process_panel::live_process_tests -- --test-threads=1
```

全仓测试还通过了 1k/10k 合成进程样本的离屏选择、排序、滚动、隐藏恢复，以及过期和缺失样本恢复。格式、尺寸和日志检查、全目标检查、严格 Clippy 与锁定构建通过。全仓 `cargo test-all` 共 126 组，3,487 项通过、0 项失败、77 项忽略。真实设备负载、原生可见反馈 P95、长期运行资源回收及其他平台行为仍待验收。

## 21 Git 固定负载暂存与撤回专项

父提交为 `b7af04d8`，主仓测试代码树为 `21223c055bb72e55e5195a9e9f97a0259b730be1`。本机使用 macOS ARM64、Rust stable 1.101.0 和 Git 2.54.0（Apple Git-157）。1k、10k、100k 三个规模分别精确运行 1 项，均通过。测试用例耗时分别为 0.71、5.19、54.23 秒。这些时间包含样本创建和功能核对，不能作为性能对比数据。

测试在每轮新的私有临时目录调用[固定样本生成器](../../../scripts/git-test/generate-workload.py)。样本含中文长路径、3 个未暂存修改、1 个已暂存修改和 1 个未跟踪文件。生产 Git 驱动暂存指定长路径，再撤回暂存。独立 Git CLI 核对目标索引内容、其他索引条目、工作区内容和未选修改。撤回后完整索引、差异和状态须与初始值一致。各轮临时根均为空，已移除。

### 复现命令

在仓库根目录运行。测试自行创建临时仓库，不接受已有仓库路径。以下命令清除继承的环境变量，禁用系统和用户 Git 配置及网络协议。各规模依次运行。每项必须显示 1 项通过。失败时停止后续规模并检查临时目录。

```sh
rustup run stable rustc -Vv
(
  for test_name in \
    fixed_workload_stage_and_unstage_preserve_other_entries \
    fixed_10k_workload_stage_and_unstage_preserve_other_entries \
    fixed_100k_workload_stage_and_unstage_preserve_other_entries
  do
    env -i PATH="$PATH" HOME="$HOME" CARGO_BUILD_JOBS=3 \
      GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_SYSTEM=/dev/null \
      GIT_CONFIG_GLOBAL=/dev/null GIT_ATTR_NOSYSTEM=1 \
      GIT_TERMINAL_PROMPT=0 GIT_ALLOW_PROTOCOL= \
      cargo +stable test --offline --locked -p operlith-infra-git \
      --test fixed_workload_index "$test_name" \
      -- --ignored --exact --nocapture --test-threads=1 || exit 1
  done
)
```

主仓 Git 包常规测试 74 项通过、0 项失败、1 项忽略。上述真实固定负载测试单独运行。格式、尺寸和日志检查、全目标检查、严格 Clippy 与锁定工作区构建通过。全仓 `cargo test-all` 共 126 组，3,487 项通过、0 项失败、75 项忽略。

### 驱动层 Release 五批复测

基线为 `4949bde4585aafab3a5f125f4ba7a56ff0c81f6d`，候选为 `f3a5528ef70f2d97ebff9859287b748b2da1c586`。使用同一台 Apple M5 Pro、64 GiB、macOS 27.2.1 ARM64，Rust stable 1.101.0，Git 2.54.0（Apple Git-157）。两版独立导出、离线锁定编译。基线和候选的测试程序 SHA-256 分别为 `b64e85a4750d87d12dc8e5fdba38dbd47ea0301096a3d8acf8c44fcf07efe171`、`ac2d71e895cbb1a9c46709b241f2fff6b18e12bf080b5ecb734abe339c318f21`。

两版 Git 驱动、基准和样本生成器源码相同。测试程序的 SHA 不同，未确认差异原因。当前主线 `cdb2b09c` 的 Git 驱动、工具和生成器源码与候选一致。其锁文件变更仅涉及 Kafka 测试依赖。此复测用于检查驱动层运行波动和回归，不证明代码带来性能改善。

每规模使用同一专属合成仓库，按基线/候选、候选/基线交替运行五批。每批每项先预热 1 次，再采样 30 次。1k、10k 使用无编译负载的重组批次。100k 单独使用 `maintenance.auto=false` 和 `gc.auto=0`。Trace2 在默认生成时观察到 maintenance、repack 和两次 pack-objects。禁用后未观察到这些进程。早期差异输出变化的原因仍未确定。早期重叠或指纹变化的批次未纳入下表。

下表的中位数为五批各自中位数的中位数。P95 为五批各自 P95 的中位数。单位均为毫秒。

| 规模 | 操作 | 基线中位数 | 候选中位数 | 基线 P95 | 候选 P95 |
| --- | --- | ---: | ---: | ---: | ---: |
| 1k | 完整刷新 | 19.246 | 19.408 | 20.682 | 22.088 |
| 1k | 单路径状态 | 6.218 | 6.216 | 6.359 | 6.372 |
| 1k | 单路径文件 | 5.710 | 5.730 | 5.832 | 5.916 |
| 10k | 完整刷新 | 22.775 | 22.717 | 24.715 | 24.539 |
| 10k | 单路径状态 | 6.915 | 6.932 | 7.175 | 7.226 |
| 10k | 单路径文件 | 6.076 | 6.053 | 6.381 | 6.249 |
| 100k | 完整刷新 | 158.730 | 157.514 | 188.020 | 179.883 |
| 100k | 单路径状态 | 15.967 | 14.683 | 16.575 | 14.978 |
| 100k | 单路径文件 | 9.930 | 10.164 | 11.024 | 10.782 |

复查条件为候选五批中至少四批高于基线中位数，且候选中位数增幅超过基线极差与基线中位数 10% 中的较大值。九项均未触发。100k 完整刷新基线各批中位数范围为 155.184 至 310.890 毫秒，单路径状态为 13.217 至 52.483 毫秒。波动较大，不能据此认定性能改善或达到可见反馈目标。各规模进程峰值 RSS 分别为 8,896,512、10,534,912、178,438,144 字节。记录包含进程 CPU、时间和逐批 P95。

1k、10k 采样前后核对 HEAD、逻辑索引、原始 index、配置、状态、原始差异和变更文件内容。100k 另核对完整 ID 差异及对象分布。两组正式样本均保持一致。专属临时仓库已清理。原生窗口、物理输入、屏幕可见时延和跨平台仍待核对。历史同产物测量见[历史 Git 验证的 P3 节](01-workbench-evidence.md)。

### Release 复现

在专用 zsh 终端的仓库根目录运行。以下命令只读取现有仓库，并在系统临时目录创建源码副本和合成样本。运行期间停止其他编译和负载。磁盘须预留数 GiB。命令失败时停止，保留临时目录核查。

```zsh
rustup run stable rustc -Vv
set -e
RUN_DIR=$(mktemp -d /tmp/operlith-git-release-XXXXXX)
RUN_DIR=$(cd "$RUN_DIR" && pwd -P)
BASE=4949bde4585aafab3a5f125f4ba7a56ff0c81f6d
CURRENT=f3a5528ef70f2d97ebff9859287b748b2da1c586
for label in base candidate; do
  if [[ "$label" == base ]]; then rev=$BASE; else rev=$CURRENT; fi
  mkdir "$RUN_DIR/$label-src"
  git archive "$rev" > "$RUN_DIR/$label.tar"
  tar -xf "$RUN_DIR/$label.tar" -C "$RUN_DIR/$label-src"
  (cd "$RUN_DIR/$label-src" && \
    CARGO_TARGET_DIR="$RUN_DIR/$label-target" CARGO_BUILD_JOBS=3 \
    cargo +stable test --offline --locked --release -p operlith-infra-git \
      --test performance --no-run --message-format=json \
      > "$RUN_DIR/$label-artifacts.jsonl")
done
artifact() {
  python3 -B - "$RUN_DIR/$1-artifacts.jsonl" <<'PY'
import json, pathlib, sys
items = [json.loads(line) for line in pathlib.Path(sys.argv[1]).read_text().splitlines()]
paths = [x["executable"] for x in items if x.get("reason") == "compiler-artifact"
         and x["target"]["name"] == "performance" and "test" in x["target"]["kind"]
         and x.get("executable")]
if len(paths) != 1:
    raise SystemExit("测试程序数量不符")
print(paths[0])
PY
}
BASE_EXE=$(artifact base)
CANDIDATE_EXE=$(artifact candidate)
shasum -a 256 "$BASE_EXE" "$CANDIDATE_EXE"
BASE_SHA=$(shasum -a 256 "$BASE_EXE" | awk '{print $1}')
CANDIDATE_SHA=$(shasum -a 256 "$CANDIDATE_EXE" | awk '{print $1}')
```

每份 JSON 应有一个 `performance` 测试程序。记录本轮程序 SHA-256，运行结束后核对一致。独立构建路径可能导致 SHA 不同，无须与本轮记录值相同。使用[固定样本生成器](../../../scripts/git-test/generate-workload.py)为每个规模创建一个新仓库。生成和运行均禁用系统及用户 Git 配置与网络协议。100k 生成时还须禁用自动维护。生成器会清除 Git 子进程的继承环境，下面用临时 Git 包装脚本传入设置。

```zsh
mkdir "$RUN_DIR/git-shim"
printf '#!/bin/sh\nexec /usr/bin/git -c maintenance.auto=false -c gc.auto=0 "$@"\n' \
  > "$RUN_DIR/git-shim/git"
chmod 700 "$RUN_DIR/git-shim/git"
env -i PATH="$RUN_DIR/git-shim:$PATH" HOME="$HOME" \
  python3 -B "$RUN_DIR/base-src/scripts/git-test/generate-workload.py" \
  --size 100000 --directory "$RUN_DIR/repo-100k"
```

上例已创建 100k 样本。1k、10k 使用相同生成器，分别改为对应数量和新目录，`PATH` 不加入包装脚本目录。每次运行前后核对 HEAD、索引、配置、状态、原始差异和变更文件。100k 追加完整 ID 差异与对象分布核对。100k 运行进程也设置自动维护选项。先用每操作 1 次核对两版，再正式采样。

```zsh
setopt pipefail
TARGET_PATH=$(python3 -B - "$RUN_DIR/base-src/scripts/git-test/generate-workload.py" <<'PY'
import runpy, sys
print(runpy.run_path(sys.argv[1])["object_path"](0).as_posix())
PY
)
git_local() {
  env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin HOME="$HOME" \
    GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_SYSTEM=/dev/null GIT_CONFIG_GLOBAL=/dev/null \
    GIT_ATTR_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 GIT_ALLOW_PROTOCOL= \
    "${maint[@]}" /usr/bin/git --no-optional-locks -C "$repo" "$@"
}
state() {
  {
    git_local rev-parse HEAD
    git_local ls-files --stage -z
    git_local status --porcelain=v1 -z --untracked-files=all
    git_local diff --binary --no-ext-diff --no-renames
    git_local diff --cached --binary --no-ext-diff --no-renames
    if [[ "$size" == 100000 ]]; then
      git_local diff --full-index --no-ext-diff --no-renames
      git_local diff --cached --full-index --no-ext-diff --no-renames
      git_local count-objects -v
    fi
    cat "$repo/.git/index" "$repo/.git/config" "$repo/untracked.txt"
  } | shasum -a 256
}
for size in 1000 10000 100000; do
  repo="$RUN_DIR/repo-$size"
  maint=()
  if [[ "$size" == 100000 ]]; then
    # 五项变量共同设置自动维护选项。
    maint=(GIT_CONFIG_COUNT=2 GIT_CONFIG_KEY_0=maintenance.auto \
      GIT_CONFIG_VALUE_0=false GIT_CONFIG_KEY_1=gc.auto GIT_CONFIG_VALUE_1=0)
  else
    env -i PATH="$PATH" HOME="$HOME" python3 -B \
      "$RUN_DIR/base-src/scripts/git-test/generate-workload.py" \
      --size "$size" --directory "$repo"
  fi
  # 100k 已由上面的包装脚本生成。
  initial=$(state)
  for batch in 1 2 3 4 5; do
    labels=(base candidate)
    if (( batch % 2 == 0 )); then labels=(candidate base); fi
    for label in "${labels[@]}"; do
      if [[ "$label" == base ]]; then exe=$BASE_EXE; else exe=$CANDIDATE_EXE; fi
      [[ "$(state)" == "$initial" ]]
      env -i PATH="$PATH" HOME="$HOME" \
        GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_SYSTEM=/dev/null GIT_CONFIG_GLOBAL=/dev/null \
        GIT_ATTR_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 GIT_ALLOW_PROTOCOL= "${maint[@]}" \
        OPERLITH_PERF_REPO="$repo" OPERLITH_PERF_PATH="$TARGET_PATH" \
        OPERLITH_PERF_DIFF_PATH="$TARGET_PATH" OPERLITH_PERF_FILE_PATH="$TARGET_PATH" \
        OPERLITH_PERF_ITERATIONS=30 /usr/bin/time -l "$exe" \
        reports_workspace_refresh_latency --ignored --exact --nocapture --test-threads=1 \
        > "$RUN_DIR/$size-$batch-$label.log" 2>&1
      grep -q 'test result: ok. 1 passed; 0 failed; 0 ignored;' \
        "$RUN_DIR/$size-$batch-$label.log"
      [[ "$(state)" == "$initial" ]]
    done
  done
done
[[ "$(shasum -a 256 "$BASE_EXE" | awk '{print $1}')" == "$BASE_SHA" ]]
[[ "$(shasum -a 256 "$CANDIDATE_EXE" | awk '{print $1}')" == "$CANDIDATE_SHA" ]]
```

上面的命令输出每批中位数、P95、进程 CPU 和峰值 RSS。正式记录还在每次进程启动和结束时保存时间。100k 正式运行前应先将两版的 `OPERLITH_PERF_ITERATIONS` 设为 1，各精确运行一次并核对状态。核对专属目录身份与内容后清理。原生可见反馈时延需独立采集。

## 22 对象树与虚拟视图专项

2026-12-30，父提交为 `6e1ac496`，测试源码树为 `3f617949334250636f9672790d6fd5d728486c68`。macOS ARM64 使用 Rust stable 1.101.0。以下为隔离候选的专项证据。

MySQL 8.4.13 的受限账号实际读取对象、权限范围和只读会话，GPUI 离屏保留 SQL 草稿。独立驱动测试确认该账号不能查询 `mysql.user`，可以读取权限允许的账号列表和会话。PostgreSQL 19 使用获授权的 Neon Free 测试连接。直接连接 Neon 计算端点，未使用 Neon 的连接池入口，启用 TLS 完整校验。真实对象、账号、排序规则和只读会话与 GPUI 草稿一并核对。新增远端 TLS 确定性回归复用 JOIN 测试辅助代码。

SQL 的 GPUI 离屏覆盖 700×640、1008×672、1024×768、1440×900。Redis 7.4.12 的独立本机实例实际运行 SCAN 和键类型映射 2 项。MongoDB 8.2.12 的独立本机实例实际验证连接和 CRUD 2 项。新增精确用例创建专属集合，列出数据库和集合后清理，结束时集合数为 0。

Redis 键树 29 项和 MongoDB 集合树 7 项 GPUI 测试使用合成数据。Redis 按游标扫描键并映射类型。MongoDB 按数据库展开集合。SQL 的 Server Objects 和虚拟会话按各引擎能力验证，不能直接套用为键或集合功能。

### 主工作区复跑

PostgreSQL 元数据精确测试 1 项通过，耗时 36.408 秒。直连使用 `verify-full`。前后核对的 JOIN 合成 Schema 数均为 0。MySQL 8.4.13 在回环端口 52682 通过 1 项，耗时 1.241 秒。握手、健康检查和 `SELECT 42` 均通过。MongoDB 8.2.12 在回环端口 52661 通过新增集合导航测试 1 项，耗时 0.54 秒。结束时专属集合数为 0。MySQL 和 MongoDB 的专属容器、网络和卷均已清理。

复用 TLS 配置辅助代码的 PostgreSQL JOIN 精确测试另有 1 项通过，耗时 9.773 秒。单列、复合和多关系等原有交互通过，前后合成 Schema 数均为 0。

目标对象测试 23 项通过、1 项忽略。虚拟视图 17 项通过、1 项忽略。导航 66 项通过。Redis 键树 29 项和 MongoDB 集合树 7 项通过。各定向筛选有交叉，不相加。主仓 `cargo fmt-check`、尺寸检查、全目标检查、严格 Clippy 和锁定工作区构建均通过。`cargo test-all` 共 122 组，3,481 项通过、0 项失败、62 项忽略。真实服务证据独立记录。

当时的原生窗口、真实 Redis 和 MongoDB 的 UI 导航、权限与重试，以及完整 DB-RED-01 至 04 矩阵仍待验收。当前证据仅覆盖列出的范围。

## 22 Redis 真实键树复验

2026-12-30，父提交为 `c24b0de6`，候选源码树为 `526618e9457a2ffb90549cbf4900dd1c44d18aa8`。macOS ARM64 使用 Rust stable 1.101.0。

独立本机 Redis 7.4.12 在回环端口 58993 运行。GPUI 离屏测试通过真实 RedisService 和驱动读取 DB 15 的 Hash 与 String。测试展开命名空间并查看两种详情，再通过 DB 菜单切到 DB 14。切换后旧详情清除，树中只有一个 String，没有保留旧 Hash。切回 DB 15 后重新展开并核对两类详情区块。测试核对键树形状和详情区块，未核对界面文本值。

测试要求两个库开始时均为空，只创建和删除本轮三个唯一合成键。结束时 DB 14 和 DB 15 均为零键，专属容器、网络和卷已清理。精确测试 1 项通过，耗时 0.186 秒。归档中缺少配置时的失败路径也已验证。

### 复现命令

为独立测试服务设置 `OPERLITH_TEST_REDIS_HOST`、`OPERLITH_TEST_REDIS_PORT` 和 `OPERLITH_TEST_REDIS_PASSWORD`。仅使用回环地址和专属端口。测试要求 DB 14 和 DB 15 均为空。

```sh
rustup run stable rustc -Vv
cargo +stable test --locked --offline -p operlith-tool-dbclient --lib \
  views::redis_live_tests::redis_key_tree_switches_databases_on_live_service -- --ignored --exact --test-threads=1
```

主仓 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all` 和 `cargo build --workspace --locked` 均通过。全仓 `cargo test-all` 共 122 组，3,483 项通过、0 项失败、64 项忽略。Redis 工具包 116 项通过、0 项失败、0 项忽略。新增真实服务测试在常规运行中忽略，已在上文单独执行。

```sh
cargo +stable test --locked --offline -p operlith-tool-redis --lib -- --test-threads=1
```

本项仅验证 Redis 的离屏键树和详情区块。MongoDB 真实 UI、原生窗口、权限与重试及完整矩阵仍待验收。

## 22 Redis ACL 撤销与重试专项

主仓父提交为 `725e1e67`，源码树为 `989b244d28bfb4bed7267d97e705d09df8ca57bf`。使用 macOS 27.2.1 ARM64、Rust stable 1.101.0 和 Redis 7.4.12。Linux ARM64 缓存镜像 ID 为 `sha256:7f7d30b7fdd09467bac58198a1f166dd69789d348d4fe859cccb20e0cf287fbe`。

归档红例在回环端口 53625 运行，精确测试未通过。普通测试账号先读取唯一合成键。独立协调程序撤销 SCAN、TYPE、GET、GETRANGE、STRLEN 和 PTTL 权限。普通连接核对各命令均返回 `NOPERM`。界面刷新后，旧键树和旧详情仍可见。恢复权限后，刷新和重新选择成功。

修复将结构化 `NOPERM` 映射为不含服务端详情的 `Forbidden`。仅当 SCAN 明确返回权限拒绝时，清除键缓存和选中详情。会话事件处理按职责拆分，保留现有确认校验。

主仓精确测试 1/1 通过，Rust 耗时 0.14 秒，回环端口为 55238。恢复权限后，独立读取和界面详情区块均可用。测试核对详情区块，未逐字核对界面值。专属容器、网络和卷清理后均为 0。

主仓常规测试中，infra-redis 为 47/0/0，tool-redis 为 116/0/0，dbclient 为 468/0/9。数字依次表示通过、失败和忽略。格式、尺寸和日志检查、全目标检查、工作区严格 Clippy、锁定构建及三个受影响包的全目标严格 Clippy 均通过。脚本语法和帮助检查通过。全仓 `cargo test-all` 共 131 套件，3,494 项通过、0 项失败、97 项忽略。真实测试单独计数。构建仍有 Apple ld `__eh_frame` 和 block v0.1.6 的既有提示。

### 复现条件与命令

使用本机 Docker Desktop 的 `desktop-linux` 和上述缓存镜像。协调程序创建专属回环服务与普通测试账号，核对撤销及恢复后的命令结果。脚本生成合成凭据，不输出凭据。结束后核对并清理本轮资源。

```sh
rustup run stable rustc -Vv
python3 -B scripts/redis-test/run_acl_revocation.py \
  --target-dir "$(pwd -P)/target/redis-acl-build"
```

本项仅验证同一 Redis 服务上的合成权限变化和 GPUI 离屏重试。其他拒绝路径、断线、原生窗口和跨平台仍待验收。任务 34 需在合流候选上复验。

## 22 MongoDB 真实对象树复验

2026-12-30，父提交为 `3dbecceb`，候选源码树为 `f2903e2f4f6f911018e1cbe18dc54d7a099f748b`。macOS ARM64 使用 Rust stable 1.101.0。

专属 Compose 服务运行 MongoDB 8.2.12，绑定回环端口 59900。GPUI 离屏测试通过真实 MongoService 和驱动加载数据库列表。展开前集合缓存为空。点击数据库后显示真实集合，点击集合后核对选中状态。输入和清除筛选后，测试创建第三个专属集合，再点击刷新并选中新集合。正常刷新不证明断线重试。

测试开始和结束时专属数据库均为零集合。测试只删除本轮成功创建的集合，专属容器、网络和卷已清理。归档精确测试 1 项通过，耗时 0.224 秒。测试不固定 MongoDB 补丁版本，实际版本由服务运行记录确认。

验收脚本曾尝试通过动态 ElementId 查找控件，等待 45 秒后失败。刷新按钮的 ElementId 与调试选择器不同。恢复已验证的调试选择器定位后，真实测试通过。

### 复现命令

仅对专属回环服务设置 `OPERLITH_TEST_MONGO_HOST`、`OPERLITH_TEST_MONGO_PORT`、`OPERLITH_TEST_MONGO_USER`、`OPERLITH_TEST_MONGO_PASSWORD` 和 `OPERLITH_TEST_MONGO_DB`。数据库须为 `operlith_objects`，开始时不得有集合。不要输出凭据。

```sh
rustup run stable rustc -Vv
cargo +stable test --locked --offline -p operlith-tool-mongodb --lib \
  views::collection_tree::live_tree_tests::database_and_collection_tree_on_live_service -- --ignored --exact --test-threads=1
```

### 主工作区实服复验

主仓候选 `f2903e2f` 使用上述精确命令复跑。MongoDB 8.2.12 在回环端口 60507 运行，1 项通过，耗时 0.281 秒。结束时专属数据库为零集合，独占容器、网络和卷均已清理。

MongoDB 工具包 108 项通过、1 项忽略。对象树筛选 7 项通过、1 项忽略。常规测试忽略真实服务用例，真实用例已单独运行。主仓格式、尺寸和日志检查、全目标编译检查、严格 Clippy 与锁定工作区构建均通过。全仓测试共 122 组，3,483 项通过、0 项失败、65 项忽略。构建仍有既有 block 0.1.6 的 Rust 未来兼容提示和 Apple 链接器的 `__eh_frame` 大小提示。

```sh
cargo +stable test --locked --offline -p operlith-tool-mongodb --lib -- --test-threads=1
cargo +stable test --locked --offline -p operlith-tool-mongodb --lib collection_tree -- --test-threads=1
cargo fmt-check
make size-check log-check
cargo check-all
cargo clippy-all
cargo build --workspace --locked
cargo test-all
```

该候选的原生窗口、权限拒绝和断线重试及完整矩阵仍待验收。集合枚举权限撤销见后续[专项](#22-mongodb-集合枚举权限撤销与重试专项)。

## 22 MongoDB 集合枚举权限撤销与重试专项

主仓基线为 `4c0ec469`，候选源码树为 `995c64d819899562eaf866d8d38fd4b8c1b563a9`。使用 macOS ARM64、Rust stable 1.101.0、Docker Desktop Engine 29.10.1 linux/ARM64 和 MongoDB 8.2.12。缓存镜像 ID 为 `sha256:e0ce8c35124d4a9f9785532d1f268f39e9728ffa1cb38f46fa482436424c4bd3`。

归档红例在回环端口 56360 运行，1 项失败。独立受限请求返回错误码 13。界面刷新后旧集合缓存和选择仍在，且没有明确权限提示。测试实际执行了恢复步骤，专属资源已清理。修复识别集合枚举的结构化权限拒绝，清除该库的旧集合和选择，显示权限提示。普通网络失败和其他库的选择保留原有处理路径，并有包内回归覆盖。

同一 GPUI 视图先加载并选择集合。独立管理员连接随后撤销目标库只读角色，保留 `listDatabases`。独立受限请求确认错误码 13 后，测试点击正常刷新。测试核对旧集合行消失、旧选择清空和明确拒绝提示。恢复角色后，独立请求成功，同一视图刷新并重新选择集合。

归档最终测试在回环端口 56990 通过 1/1，耗时 1.01 秒。主仓测试在端口 57189 通过 1/1，耗时 1.00 秒。专属容器、网络和卷清理后均为 0。

同一主仓候选的健康导航测试 `views::collection_tree::live_tree_tests::database_and_collection_tree_on_live_service` 在回环端口 57445 通过 1/1，耗时 0.18 秒。该专属库测试前后均无集合。容器、网络和卷已清理。MongoDB 基础设施库测试 41/0/0，工具库测试 109/0/2。数字依次表示通过、失败和忽略。格式、尺寸和日志检查、全目标检查、严格 Clippy 和锁定工作区构建均通过。全仓 `cargo test-all` 共 131 组，3,495 项通过、0 项失败、98 项忽略。两项真实测试单独计数。构建仍有 Apple 链接器 `__eh_frame` 和 block v0.1.6 未来兼容性提示。

### 复现命令

脚本只使用本机专属回环服务、合成账号和测试库。脚本核对权限撤销与恢复，并清理本轮资源。

```sh
rustup run stable rustc -Vv
python3 -B scripts/mongo-test/run_acl_revocation.py --target-dir "$PWD/target"
```

本项只覆盖集合枚举的权限拒绝。该候选未覆盖真实断线恢复。后续停启验证见[停机与手动重试专项](#22-mongodb-停机与手动重试专项)。其他拒绝路径、原生窗口、跨平台和完整 DB-RED-01 至 04 矩阵仍待验收。任务 34 需在合流候选上复验。

## 22 MongoDB 停机与手动重试专项

基线为 `3439510b`，冻结测试源码树为 `1f8152c8b7d3b09321b499849926f42c62e4c23c`。使用 macOS ARM64、Rust stable 1.101.0、Docker Desktop Engine 29.10.1 Linux ARM64 和 MongoDB 8.2.12。复用[权限专项](#22-mongodb-集合枚举权限撤销与重试专项)的缓存镜像。本项新增一个默认忽略的 GPUI 离屏实服回归，并扩展联合服务脚本。

独占 Compose 项目使用随机回环端口和专属命名卷。停启保持同一容器 ID、端口及合成数据。独立低权限连接先确认目标库有一个集合。GPUI 树加载并选中该集合后，协调程序按完整 ID 停止容器，核对停机状态和回环 TCP 不可连接。

同一视图点击刷新。读取结束后，旧集合行和选择仍保留。测试核对普通读取失败提示，且未显示权限拒绝或空库状态。协调程序启动同一容器并核对健康和端口。管理员添加第二个合成集合，独立同权限请求核对两个集合。原视图保持连接 ID。手动刷新前旧错误和旧集合仍在。点击刷新后错误消失，可选择新集合。

主仓停启测试在端口 60093 通过 1/1，耗时 21.31 秒。主仓默认权限测试在端口 60214 通过 1/1，耗时 1.01 秒。两轮专属容器、网络和卷清理后均为 0。

MongoDB 工具库常规测试 109 项通过、0 项失败、3 项忽略。主仓 Python 语法与脚本帮助检查、`cargo fmt --all -- --check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all` 和锁定工作区构建均通过。全仓 `cargo test-all` 共 131 组，3,495 项通过、0 项失败、100 项忽略。两项真实测试单独运行。构建仍有 Apple 链接器 `__eh_frame` 和 block v0.1.6 的未来兼容提示。

### 复现命令

脚本核对专属服务身份、停启状态和回环端口。停启使用同一资源，数据由专属命名卷保留。结束后清理本轮资源。默认不传 `--case` 时仍运行权限撤销用例。

```sh
rustup run stable rustc -Vv
python3 -B scripts/mongo-test/run_acl_revocation.py --case outage --target-dir "$PWD/target"
```

本项只验证服务真实停启后的手动重试。其他断线方式、其他权限路径、原生窗口、跨平台和完整 DB-RED-01 至 04 矩阵仍待验收。任务 34 需在合流候选上复验。

## 23 结果导出专项

2026-12-30，父提交为 `c1aad403`，候选测试源码树为 `01322d8b721f7d78f47037ee28e2086a94db544e`。macOS ARM64 使用 Rust stable 1.101.0。

本机临时 SQLite 提供 205 行查询结果。GPUI 离屏测试通过正式 QueryTab 运行查询，点击下一页，选中第 2 页中 ID 为 101 和 103 的记录。输入列筛选后，仅保留 id、note、bucket 三列。测试通过 `write_atomic_with` 在目标目录写入临时文件，完成同步后替换目标，生成 CSV 和 JSONL。

测试回读 CSV 并逐字节核对完整预期。JSONL 逐行解析后核对相同的行序、字段和值。两种格式都覆盖超过 8 KiB 的长值、逗号、引号和字段内换行，且不包含隐藏列。再选中 ID 为 102 的记录后，测试先确认当前三行可导出且范围已变化，再核对旧导出预览被拒绝。测试未打开保存对话框。成功路径先移除本次 SQLite 连接池缓存，再显式检查临时目录清理。

### 复现命令

```sh
rustup run stable rustc -Vv
cargo +stable test --offline --locked -p operlith-tool-dbclient --lib \
  views::result_panel::export::live_tests::sqlite_visible_result_exports_and_rejects_stale_selection \
  -- --exact --test-threads=1
cargo +stable fmt -p operlith-tool-dbclient -- --check
cargo +stable clippy --offline --locked -p operlith-tool-dbclient --lib --tests -- -D warnings
```

### 主工作区复跑

新测试 1 项通过。导出筛选 2 项、结果面板 67 项、QueryTab 31 项通过。QueryTab 另有 3 项忽略。各筛选范围有交叉，不相加。主仓格式、尺寸和日志检查、全目标编译检查、严格 Clippy 与锁定工作区构建均通过。全仓测试共 122 组，3,482 项通过、0 项失败、62 项忽略。构建仍有既有 block 0.1.6 的 Rust 未来兼容提示和 Apple 链接器的 `__eh_frame` 大小提示。

```sh
cargo +stable test --locked --offline -p operlith-tool-dbclient --lib result_panel::export -- --test-threads=1
cargo +stable test --locked --offline -p operlith-tool-dbclient --lib views::result_panel -- --test-threads=1
cargo +stable test --locked --offline -p operlith-tool-dbclient --lib views::query_tab::tests -- --test-threads=1
cargo fmt-check
make size-check log-check
cargo check-all
cargo clippy-all
cargo build --workspace --locked
cargo test-all
```

原生窗口和系统保存对话框未在本项测试。任务 13 已单独验证 10k/100k、22 列的驱动分页和预算截断。宽表、比较、写入身份、内存预算与各平台的完整矩阵仍待验收。

## 23 结果比较专项

2026-12-30，父提交为 `5ae2fc4f`，候选测试源码树为 `ce92ae15da738db0f41355e103b2a70d8316b26b`。本轮使用 macOS ARM64 和 Rust stable 1.101.0。

临时 SQLite 包含有主键和无稳定键的两类测试表。GPUI 离屏测试通过 QueryTab 查询，等待真实元数据加载，再通过 ResultPanel 方法保存基准。测试倒序查询后检查差异，并通过面板方法打开和关闭比较对话框。基准捕获和比较使用面板方法，未点击工具栏按钮。

有主键的结果按实际排序后的行核对变更、新增、删除和未变各一条。测试同时核对新旧值及行列位置。无稳定键的结果不推断行增删改，界面明确提示“行差异未判定”。

归档定向测试 1 项通过，耗时 0.39 秒。格式和严格 Clippy 通过，临时数据库已清理。

### 主工作区复跑

精确比较测试 1 项通过。结果差异测试 9 项通过。QueryTab 测试 94 项通过、3 项忽略。各筛选范围有交叉，不相加。主仓格式、尺寸和日志检查、全目标编译检查、严格 Clippy 与锁定工作区构建均通过。全仓测试共 122 组，3,483 项通过、0 项失败、62 项忽略。构建仍有既有 block 0.1.6 的 Rust 未来兼容提示和 Apple 链接器的 `__eh_frame` 大小提示。

```sh
cargo +stable test --locked --offline -p operlith-tool-dbclient --lib \
  views::query_tab::comparison_live_tests::sqlite_query_snapshots_compare_by_real_metadata -- --exact --test-threads=1
cargo +stable test --locked --offline -p operlith-tool-dbclient --lib views::result_diff -- --test-threads=1
cargo +stable test --locked --offline -p operlith-tool-dbclient --lib views::query_tab -- --test-threads=1
```

其余检查命令见[结果导出专项](#23-结果导出专项)。大负载比较、原生窗口、跨平台和完整结构化结果矩阵仍待验收。

## 23 SQLite 比较工具栏专项

主仓父提交为 `139eadee`，源码树为 `f6b6365da9b607098fc13b6d27e3a70c78ecf145`。使用 macOS ARM64、Rust stable 1.101.0 和本机临时 SQLite。GPUI 测试窗口通过 QueryTab 的测试动作执行查询，未独立验收点击运行按钮。

测试点击比较菜单保存基准。独立 SQLite 驱动更新、删除和插入合成行后，QueryTab 再次读取结果。测试点击菜单打开比较对话框，再复制完整报告。报告包含变更、新增、删除和未变各一行，并核对旧值、新值、待删值和新增值。测试关闭对话框并点击清除基准菜单项。复制只使用测试窗口的隔离剪贴板。

独立驱动回读数据库，结果为 `(1,new-value)`、`(3,added-value)`、`(4,same-value)`。两个驱动的连接池缓存均已移除，临时数据库目录已清理。此项未覆盖可见过滤。原生窗口、宽表内存完整矩阵和跨平台仍待验收。任务 34 需在合流候选上复验。

### 复现命令

```sh
rustup run stable rustc -Vv
cargo +stable test --locked --offline -p operlith-tool-dbclient --lib \
  views::query_tab::comparison_live_tests::sqlite_comparison_toolbar_copies_real_result_diff \
  -- --exact --test-threads=1
cargo +stable test --locked --offline -p operlith-tool-dbclient --lib \
  views::query_tab -- --test-threads=1
cargo +stable clippy --offline --locked -p operlith-tool-dbclient --lib --tests -- -D warnings
```

主仓精确测试通过 1 项，耗时 0.23 秒。QueryTab 测试 96 项通过、0 项失败、4 项忽略。格式、尺寸和日志检查、全目标检查、严格 Clippy、工具包定向严格 Clippy 与锁定工作区构建均通过。全仓 `cargo test-all` 共 130 组，3,492 项通过、0 项失败、93 项忽略。构建仍有 Apple ld `__eh_frame` 和 block v0.1.6 的既有提示。

## 23 宽表预算与事务统计专项

主仓父提交为 `2b804aa2`，候选源码树为 `1ef480ba756a03e87c0592b405b4d3a62c2b6632`。使用 macOS 27.2.1 ARM64 和 Rust stable 1.101.0。

归档第一轮用真实 SQLite 10k×22 宽表和 GPUI 离屏测试复现问题。共享预算拒绝结果后，结果状态已为 `Released`，翻页控件不可见，但内部分页仍保留。第二轮在真实 SQLite 手动事务中执行 COUNT，再暂缓返回。旧分页清理被事务保护拦住，旧分页仍留在查询标签中。

修复在结果确实保留后才设置分页、排序和请求行标识。预算拒绝时清除旧分页和写入上下文。手动事务 COUNT 没有独立取消句柄，任务保留至实际返回。旧翻页不能启动查询。事务仍可在统计结束后回滚。

归档测试分别生成专属临时 SQLite 的 10k 和 100k 行、22 列数据。GPUI 核对第 1、2 页的真实行 ID 和定位键。独立驱动回读 COUNT 和第 1、100、101、末行的键与内容。测试通过另一结果的预算占用触发 LRU 释放和预算拒绝，检查草稿保留。释放占用后重新运行和翻页。事务用例使用真实 SQLite 执行 COUNT，只暂缓交付结果，核对任务保留、旧翻页不执行、回滚和清理。

### 复现命令

在仓库根目录运行。Python 3 用于生成专属临时负载。宽表测试默认忽略，须显式运行精确名称。测试自行清理临时库和连接池。

```sh
rustup run stable rustc -Vv
python3 -B scripts/db-test/test_sqlite_workload.py
cargo +stable test --locked --offline -p operlith-tool-dbclient --lib \
  views::query_tab::wide_budget_live_tests::sqlite_wide_pages_recover_after_shared_budget_release \
  -- --ignored --exact --test-threads=1
cargo +stable test --locked --offline -p operlith-tool-dbclient --lib \
  views::query_tab::tests::transaction_running_tests::budget_rejection_preserves_pending_transaction_count \
  -- --exact --test-threads=1
```

本项核对共享结果预算的账面占用与释放，不测进程实际 RSS。原生窗口、跨平台和完整结构化结果矩阵仍待验收。任务 34 需在合流候选上复验。

主仓宽表精确测试 1/1 通过，耗时 2.80 秒。两种规模均完成分页与恢复。拒绝后分页、目标、键和来源均为空，分页控件不可见。事务测试前缀共 3 项通过，耗时 0.33 秒，包含新的 COUNT 用例。QueryTab 测试 97 项通过、0 项失败、5 项忽略。

格式、尺寸和日志检查、全目标检查、严格 Clippy、锁定工作区构建及 dbclient 的 `--lib --tests` 严格 Clippy 均通过。Python 负载生成器测试 3/3 通过。全仓 `cargo test-all` 共 131 套件，3,493 项通过、0 项失败、96 项忽略。构建仍有 Apple ld `__eh_frame` 和 block v0.1.6 的既有提示。

## 24 HTTP 取消结果专项

2026-12-30，父提交为 `dc6c7638`，候选源码树为 `87ceec7e05d8476d27e9962ebead0b4f35fb179a`。macOS ARM64 使用 Rust stable 1.101.0。

隔离候选对同一实际 POST 先运行回归测试。旧版仅因提示文字与预期不符而失败。修复后，活动请求取消时显示“已停止本地等待，服务端结果未知，请核对后决定是否重试”。请求取消和代次检查保持不变。gRPC 描述导入与 Service 发现保留各自的取消提示。

专属回环 HTTP 服务的取消实验路由只接受固定合成标记。服务端收到并记录一次 POST，尚未回复时客户端取消。测试随后放行服务端完成处理。GPUI 离屏通过真实应用服务发送新的 GET，核对成功响应和旧回调被拒绝。旧回调没有覆盖新结果或提示。服务端最终接收计数为 1。

### 复现条件与命令

仅在独立 HTTP 测试服务启用 `OPERLITH_API_CANCEL_OUTCOME_TEST=1`。使用单独的回环端口映射到容器 8080，并将当前 `scripts/api-test/server.py` 只读挂载到 `/app/server.py`。将 `OPERLITH_TEST_API_CANCEL_PORT` 设为该回环端口。每轮使用新的服务实例，避免复用已处理的测试标记。

```sh
rustup run stable rustc -Vv
cargo +stable test --locked --offline -p operlith-tool-api --lib \
  view::cancel_outcome_live_tests::http_cancel_reports_unknown_remote_outcome_on_live_service \
  -- --ignored --exact --test-threads=1
```

### 主工作区复跑

主仓候选 `87ceec7e` 的精确实服测试独立运行两次，各通过 1 项。使用本机 Docker Desktop 29.10.1 和已有 ARM64 镜像 `operlith-api-http-test:python-3.12.11-alpine-3.22`。第二次回环端口 63889 映射到容器 8080，健康检查通过。Rust 测试耗时 0.11 秒，测试进程耗时 0.665 秒。Python 语法检查通过，五文件复跑前后 SHA 一致。专属容器和网络已清理。

API 工具包 74 项通过、0 项失败、4 项忽略。取消筛选 4 项通过、0 项失败、1 项忽略。真实服务测试在常规运行中忽略，已单独执行。主仓格式、尺寸和日志检查、全目标编译检查、严格 Clippy 与锁定工作区构建均通过。全仓测试共 122 组，3,483 项通过、0 项失败、67 项忽略。构建仍有既有 block 0.1.6 的 Rust 未来兼容提示和 Apple 链接器的 `__eh_frame` 大小提示。

```sh
cargo +stable test --locked --offline -p operlith-tool-api --lib -- --test-threads=1
cargo +stable test --locked --offline -p operlith-tool-api --lib cancel -- --test-threads=1
cargo fmt-check
make size-check log-check
cargo check-all
cargo clippy-all
cargo build --workspace --locked
cargo test-all
```

本项覆盖 HTTP 合成写入已收到后的本地取消与结果提示。原生窗口和跨平台仍待验收。

## 24 gRPC 取消结果专项

2026-12-30，父提交为 `d92b1554`。最终测试与复现源码树为 `a17c9cb5be029b911df7ffbf537ba2c88a2c991e`。本项未新增产品接口。macOS ARM64 使用 Rust stable 1.101.0、Docker Engine 29.10.1 和 Compose 5.8.1。

专属 gRPC 服务从现有 Dockerfile 构建 ARM64 镜像。镜像 ID 为 `sha256:eb2925aad9bd9626428aa28c781fc8b0ebcc1e6ca5c31dee20fe82a20d72d5a8`。源码清单 SHA-256 为 `cd0af3aecc20140299377a71a79cbffac431c6d9e69d1c3656472e833080f05d`。测试开关仅启用固定的合成消息。控制查询使用独立 gRPC 连接。

错误 Method 返回 `InvalidConfig` 后，服务状态为 `attempts=0;applied=0;released=0`。真实写入 RPC 先在服务进程内记录一次合成改变。客户端取消时，服务尚未放行响应，状态为 `1/1/0`。放行并独立回读后状态为 `1/1/1`。GPUI 离屏核对未知结果提示，随后发送真实请求。旧回调未覆盖新响应或提示。该实验验证进程内合成状态，不证明外部业务数据已持久化。

归档精确测试 1 项通过，耗时 0.15 秒。主仓精确测试 1 项通过，Rust 测试耗时 0.16 秒，测试进程耗时 5.511 秒。回环端口 49641 映射至容器 50051，健康与 TCP 检查通过。专属容器和网络已清理，无数据卷。四个实服文件的 SHA 在复跑前后一致。独立 gRPC manifest 格式、2 项测试和严格 Clippy 均通过。

四个文件的 SHA-256 如下。

| 文件 | SHA-256 |
|---|---|
| `crates/operlith-tool-api/src/grpc_cancel_outcome_live_tests.rs` | `b8eb38224af188cd795bf0229083edfe0cda990b6c185a946f40808dd7b23a25` |
| `crates/operlith-tool-api/src/view.rs` | `cd67b0ac0e5fa1007940bf1a14a24c62d75730f91e601555fe0f07b6197321b6` |
| `scripts/api-test/grpc/src/cancel_outcome.rs` | `ef622c70bc46296fe6b45f11a1f85d267ecbf9eabdd53ff6f8c93e4e13ce223a` |
| `scripts/api-test/grpc/src/main.rs` | `3a25d72da948b34bfed210673672d0524b51f2a17a6b64211fa3ce7541313d2d` |

### 构建与复现

仅在 macOS ARM64 的本机 `desktop-linux` 上使用专属测试镜像。先核对上下文为本机 Docker socket。构建可能需要获取 Dockerfile 锁定的基础镜像与依赖。已有同名镜像时先核对源码标签和镜像 ID，不覆盖未知镜像。

```sh
set -o pipefail
SOURCE_SHA=$(find scripts/api-test/grpc -type f -print | LC_ALL=C sort | xargs shasum -a 256 | shasum -a 256 | awk '{print $1}')
IMAGE_TAG="operlith-grpc-cancel-test:$(printf %s "$SOURCE_SHA" | cut -c1-16)"
test "$(uname -s)" = Darwin && test "$(uname -m)" = arm64 || exit 1
test "$(docker context inspect desktop-linux --format '{{.Endpoints.docker.Host}}')" = "unix://$HOME/.docker/run/docker.sock" || exit 1
docker --context desktop-linux image inspect "$IMAGE_TAG" --format '{{.Id}} {{index .Config.Labels "org.operlith.test.grpc-source"}}'
```

若镜像不存在且已确认本机上下文，可构建专属镜像。构建后核对镜像平台、ID 和源码标签。若标签不符，停止测试。

```sh
if docker --context desktop-linux image inspect "$IMAGE_TAG" >/dev/null 2>&1; then
  echo '同名镜像已存在，请先核对标签与 ID'
  exit 1
fi
docker --context desktop-linux buildx build --load --platform linux/arm64 --pull=false \
  --label "org.operlith.test.grpc-source=$SOURCE_SHA" --tag "$IMAGE_TAG" \
  --file scripts/api-test/grpc/Dockerfile scripts/api-test/grpc
docker --context desktop-linux image inspect "$IMAGE_TAG" \
  --format '{{.Os}}/{{.Architecture}} {{.Id}} {{index .Config.Labels "org.operlith.test.grpc-source"}}'
```

使用唯一 Compose 项目、`restart: unless-stopped` 和 `pull_policy: never`。仅将容器 50051 映射到 `127.0.0.1` 的随机端口。设置 `OPERLITH_API_GRPC_CANCEL_TEST=1`，不挂载文件、数据卷或证书。启动前检查项目无资源冲突。启动后核对完整容器 ID、项目与服务标签、镜像 ID、端口、健康状态及网络归属。将核对后的数字端口设为 `PORT`。

```sh
export CARGO_TARGET_DIR="$(pwd -P)/target/grpc-cancel-tests"
rustup run stable rustc -Vv
cargo +stable fmt --manifest-path scripts/api-test/grpc/Cargo.toml -- --check
cargo +stable test --offline --locked --manifest-path scripts/api-test/grpc/Cargo.toml
cargo +stable clippy --offline --locked --manifest-path scripts/api-test/grpc/Cargo.toml --all-targets -- -D warnings
OPERLITH_TEST_API_GRPC_CANCEL_PORT="$PORT" cargo +stable test --offline --locked \
  -p operlith-tool-api --lib \
  view::grpc_cancel_outcome_live_tests::grpc_cancel_reports_unknown_remote_outcome_on_live_service \
  -- --ignored --exact --nocapture --test-threads=1
```

确认精确测试实际运行 1 项。核对状态为 `0/0/0`、`0/0/0`、`1/1/0` 和 `1/1/1`，分别对应初始、错误目标、取消时和放行后。清理前重新核对完整 ID、标签、端口、无挂载及网络关联。只清理该项目的容器和网络，保留镜像。核对失败时停止清理。

主仓 API 工具包 74 项通过、0 项失败、5 项忽略。gRPC 筛选 17 项通过、0 项失败、2 项忽略。真实服务测试单独执行，不与常规测试相加。格式、源码尺寸与日志检查、全目标编译检查、严格 Clippy 和锁定工作区构建均通过。全仓 `cargo test-all` 共 122 组，3,483 项通过、0 项失败、68 项忽略。

```sh
cargo +stable test --locked --offline -p operlith-tool-api --lib -- --test-threads=1
cargo +stable test --locked --offline -p operlith-tool-api --lib grpc -- --test-threads=1
cargo fmt-check
make size-check log-check
cargo check-all
cargo clippy-all
cargo build --workspace --locked
cargo test-all
```

任务 24 的原生窗口、跨平台及其他请求场景仍待验收。合成状态不能证明外部业务持久化。

## 25 Kafka 验收范围

任务 25 按 Kafka 现行范围执行。Schema Registry、Kafka Connect 和 Broker 指标按各自能力与权限核对。
ksqlDB 查询和独立 ACL 编辑已退出用户界面与主动验收。历史驱动、存量配置字段和内部回归继续保留，避免破坏已有配置。
下列专项记录各自的候选和环境。见 [Kafka 现行范围](../../07-kafka-workbench.md#现行范围与历史兼容)。

## 25 Kafka 持续读取专项

2026-12-30，父提交为 `8a74c277`。测试与复现源码树为 `d7add5f817de84a1bea22923003efc3119860588`。本项使用 macOS ARM64、Rust stable 1.101.0 和本机 Docker Desktop。真实测试使用 Apache Kafka 4.0.0 的 linux/arm64 镜像，镜像 ID 为 `sha256:3f7b939115cd4872e9cee9369d80bd69712fde55f9902f46d793f64848dedc75`。归档实服使用回环端口 50204，精确测试通过 1 项。

测试通过真实驱动创建独占 Topic，并写入分区 0 的偏移 0。持续读取任务收到该消息后，协调程序停止专属 Broker，并核对容器确已停止。协调程序使用原容器和命名卷启动 Broker，核对恢复健康后才放行测试。测试再写入偏移 1 和 2，检查同一读取任务收到的分区、偏移和值。三条消息顺序正确，未重复或遗漏。测试还核对独立合成参考消费组的已提交偏移仍为 0，并取消读取、等待任务退出。

归档实服观测到 1 次连接事件、0 次重连事件。此次结果证明停启后继续读取及退出，不证明界面连接状态或重连退避分支。消费组偏移只核对本轮合成参考组。任务 25 的其他范围仍待验收。

### 复现条件与命令

使用独占的本机 ARM64 Compose 项目。协调程序先核对 `desktop-linux` 指向本机 Docker socket，并检查镜像 ID、专属标签、端口、网络、卷及非特权配置。项目名、测试 Topic、参考组和 KRaft 集群 ID 每轮独立生成。不要使用现有业务 Broker。镜像必须已在本机，启动时禁止拉取。

Compose 使用单节点 KRaft，关键参数如下。协调程序把 `PORT` 设为本轮可用的回环端口，同时用于宿主机映射、外部监听和对外公布地址。

| 参数 | 值 |
|---|---|
| 镜像与平台 | `apache/kafka:4.0.0`，`linux/arm64` |
| `CLUSTER_ID` | 本轮随机生成的 KRaft 集群 ID |
| `KAFKA_NODE_ID`、`KAFKA_PROCESS_ROLES` | `1`、`broker,controller` |
| `KAFKA_CONTROLLER_QUORUM_VOTERS` | `1@kafka:29093` |
| `KAFKA_LISTENERS` | `INTERNAL://0.0.0.0:9092,EXTERNAL://0.0.0.0:PORT,CONTROLLER://0.0.0.0:29093` |
| `KAFKA_ADVERTISED_LISTENERS` | `INTERNAL://kafka:9092,EXTERNAL://127.0.0.1:PORT` |
| `KAFKA_LISTENER_SECURITY_PROTOCOL_MAP` | `INTERNAL:PLAINTEXT,EXTERNAL:PLAINTEXT,CONTROLLER:PLAINTEXT` |
| 内部监听与控制器 | `KAFKA_INTER_BROKER_LISTENER_NAME=INTERNAL`，`KAFKA_CONTROLLER_LISTENER_NAMES=CONTROLLER` |
| 日志和自动创建 | `KAFKA_LOG_DIRS=/var/lib/kafka/data`，`KAFKA_AUTO_CREATE_TOPICS_ENABLE=false` |
| 单节点复制 | `KAFKA_OFFSETS_TOPIC_REPLICATION_FACTOR=1`，`KAFKA_OFFSETS_TOPIC_NUM_PARTITIONS=1`，`KAFKA_TRANSACTION_STATE_LOG_REPLICATION_FACTOR=1`，`KAFKA_TRANSACTION_STATE_LOG_MIN_ISR=1` |
| 消费组等待 | `KAFKA_GROUP_INITIAL_REBALANCE_DELAY_MS=0` |
| 端口与卷 | `127.0.0.1:PORT:PORT`，专属命名卷分别挂载至 `/var/lib/kafka/data`、`/etc/kafka/secrets`、`/mnt/shared/config` |

服务设置 `restart: unless-stopped`。健康检查使用 `kafka-broker-api-versions.sh` 连接本轮端口。协调程序先编译测试，再启动并核对服务健康。测试读到偏移 0 后，在私有目录创建 `ready_stop`。协调程序核对完整容器 ID、卷和网络，停止并确认停机，再启动同一容器。健康和身份核对通过后创建 `restarted`。测试结束后核对结果，再清理本轮专属资源。无法确认归属时保留资源并停止清理。

协调程序向测试进程设置 `OPERLITH_TEST_KAFKA_BOOTSTRAP=127.0.0.1:PORT`、`OPERLITH_TEST_KAFKA_CLUSTER_ID` 和 `OPERLITH_TEST_KAFKA_TAIL_STAGE`。最后一项指向私有阶段目录，其中 `identity` 保存本轮随机标识。测试先核对实际集群 ID。以下命令须由已完成上述隔离和阶段协调的程序执行。单独设置地址不能完成停启验收。

```sh
rustup run stable rustc -Vv
cargo +stable test --locked --offline -p operlith-infra-kafka \
  --features cmake-build --test kafka_tail_recovery \
  kafka_tail_recovers_after_broker_restart_and_stops \
  -- --ignored --exact --nocapture --test-threads=1
```

### 主工作区复跑

主仓候选 `d7add5f8` 精确实服测试通过 1 项，Rust 测试耗时 23.30 秒。回环端口为 51391。停机请求至确认停止耗时 1,220 毫秒，启动至健康核验耗时 19,507 毫秒。停机请求至恢复健康共 20,726 毫秒，健康确认至测试退出为 1,684 毫秒。这些时间包含 Broker 停启和健康检查，不能作为产品读取延迟。取消并等待读取任务退出耗时 373 毫秒。

同一任务按序收到 3 条真实消息，连接事件为 1 次，重连事件为 0 次。参考消费组偏移仍为 0。主仓测试源码的 SHA 在复跑前后一致。已核对本轮容器、网络和 3 个命名卷均无剩余。

启用 `cmake-build` 后，Kafka 基础设施库测试 59 项通过、0 项失败、0 项忽略。新增集成测试在常规运行中忽略，已单独实服运行 1 项。该特性的全目标严格 Clippy 通过。工作区格式、尺寸和日志检查、全目标编译检查、严格 Clippy 与锁定构建均通过。全仓 `cargo test-all` 共 123 组，3,483 项通过、0 项失败、69 项忽略。

```sh
cargo +stable test --locked --offline -p operlith-infra-kafka --features cmake-build --lib -- --test-threads=1
cargo +stable clippy --locked --offline -p operlith-infra-kafka --features cmake-build --all-targets -- -D warnings
cargo fmt-check
make size-check log-check
cargo check-all
cargo clippy-all
cargo build --workspace --locked
cargo test-all
```

## 25 Kafka 停止状态专项

2026-12-30，主仓候选父提交为 `4864cf16`，源码树为 `c50f4c890ff8c5b63fdaf40704e198153c3bddea`。使用 macOS ARM64 和 Rust stable 1.101.0。

归档红例 0 项通过、1 项失败。驱动仍在等待退出时，旧界面已解除运行占用并允许再次启动。修复复用取消信号显示停止中。驱动退出前禁用重复启动。界面保留已有记录，忽略迟到事件，并显示退出错误。另一个离屏测试检查上下文失效后旧任务不能更新当前状态。

主仓 GPUI 离屏定向测试 2 项通过。Kafka 工具包 70 项通过、0 项失败、1 项忽略。格式、尺寸和日志检查、全目标检查、严格 Clippy 与锁定构建通过。全仓 `cargo test-all` 共 125 组，3,487 项通过、0 项失败、72 项忽略。

```sh
rustup run stable rustc -Vv
cargo +stable test --locked --offline -p operlith-tool-kafka --lib \
  visual_tail_stop_tests -- --test-threads=1
```

本项使用受控驱动验证界面停止和退出次序。此前真实驱动的 Broker 停启证据见[持续读取专项](#25-kafka-持续读取专项)。真实 Broker 与 GPUI 的联合验证见下一节。

## 25 Kafka 视图实服专项

父提交为 `f3a5528e`，候选代码树为 `a20e0b369d34ebb7e567bb5fbcdc9ef53f837b9e`。使用 macOS ARM64、Rust stable 1.101.0 和专属 Apache Kafka 4.0.0。镜像 ID 为 `sha256:3f7b939115cd4872e9cee9369d80bd69712fde55f9902f46d793f64848dedc75`。

测试核对专属集群 ID 后创建独立 Topic。离屏测试点击实时消费和开始后，同一视图收到偏移 0。测试创建 `ready_stop`，协调程序核对容器、卷和网络身份后停止 Broker。原容器恢复健康且资源身份一致后，协调程序创建 `restarted`。测试写入偏移 1 和 2，核对同一读取任务的三条消息及视图行。点击停止后，测试等待驱动返回和界面完成，并核对已有记录仍保留。

主仓实服回环端口为 61025，精确测试通过 1 项，Rust 耗时 20.31 秒。停机请求至确认停止耗时 1,143 毫秒，同容器启动至健康核验耗时 17,866 毫秒，停机请求至恢复共 19,010 毫秒。停止点击至驱动返回耗时 266 毫秒，至界面完成耗时 270 毫秒。这些数据仅代表本轮本机观测。测试记录 0 次重连事件、1 次连接事件，不能据此认定重连退避分支已执行。已核对本轮容器、网络和卷均无剩余。

首轮实服的消息与停止断言完成后，GPUI 测试仍在退出检查时失败。诊断日志确认真实后台线程唤醒被调度器记录为非确定性活动。测试按仓库已有真实 I/O 用法启用 `cx.executor().allow_parking()` 后复验通过。产品代码与业务断言未因此改变。新增依赖仅为 tool-kafka 测试使用的 Kafka 驱动。

### 复现条件与命令

复用[持续读取专项](#25-kafka-持续读取专项)的 Compose 隔离参数、资源核对和停启步骤。协调程序必须先核对本机 `desktop-linux`、镜像 ID、专属完整容器 ID、卷、网络和回环端口。不要连接业务 Broker。协调程序向测试设置 `OPERLITH_TEST_KAFKA_BOOTSTRAP=127.0.0.1:PORT`、`OPERLITH_TEST_KAFKA_CLUSTER_ID` 和 `OPERLITH_TEST_KAFKA_TAIL_STAGE`。私有阶段目录的 `identity` 保存本轮随机标识。

以下精确命令须由完成上述隔离和阶段协调的程序执行。测试写入 `ready_stop` 后，协调程序才可停止 Broker。恢复健康并核对原资源后，协调程序写入 `restarted`。测试结束后核对结果并清理本轮专属资源。

```sh
rustup run stable rustc -Vv
cargo +stable test --locked --offline -p operlith-tool-kafka --lib \
  tests::visual_live_tail_tests::kafka_view_keeps_same_tail_after_broker_restart \
  -- --ignored --exact --nocapture --test-threads=1
```

### 主工作区检查

Kafka 工具包常规测试 70 项通过、0 项失败、2 项忽略。真实服务测试单独运行。格式、尺寸和日志检查、全目标编译检查、严格 Clippy 与锁定工作区构建均通过。全仓 `cargo test-all` 共 126 组，3,487 项通过、0 项失败、76 项忽略。原生窗口、跨平台、重连退避以及任务 25 的其他验收范围仍待核对。

## 25 Kafka 持续读取连接确认专项

2026-12-30，父提交 `139c15c4`，最终候选源码树 `7225cac05545ba9aab1ab35b915afcc5a60cb92b`。使用 macOS ARM64、Rust stable 1.101.0 和本机 Docker Desktop。

归档红例确认无 Kafka 协议响应时驱动提前报告已连接。GPUI 离屏红例确认界面在连接事件前显示实时消费中。起点为最早或最新时，驱动查询分区起止 Offset。显式指定 Offset 或从恢复位置继续时，驱动核对分区元数据。界面先显示连接中，收到连接事件后显示实时状态。重连保留读取位置。

归档基线的真实 Broker 停启测试通过 1 项，恢复耗时 19.572 秒。第一版候选每次最多等待 200 毫秒，三次重连分别在 1,335、2,176、3,042 毫秒发生。任务在 4,017 毫秒以 Network 错误退出，早于 Broker 约 19.5 秒的恢复时间。

最终候选按配置时限执行每次原生查询，在调用前后检查取消。原生查询不能立即中断，界面保持停止中直到调用实际返回。重连间隔仍为 500 毫秒，最多尝试 3 次。停止耗时取决于当前查询的剩余时限。无协议回环测试将请求时限设为 500 毫秒，核对取消后任务正常返回并完成线程回收，且没有连接事件。该测试通过 1 项。

归档真实 Apache Kafka 4.0.0 停启联合测试通过 1 项，Rust 耗时 20.79 秒，Broker 恢复耗时 19.454 秒。同一视图收到 3 条消息，连接事件 1 次、重连事件 0 次。专属资源已清理。该结果不证明重连事件分支已执行。

主工作区空 Topic 测试通过 1 项，耗时 1.26 秒，回环端口为 56424。测试确认连接后等待 500 毫秒，未收到消息，再取消并等待退出。主工作区停启联合测试通过 1 项，耗时 20.70 秒，回环端口为 56442。

本轮停止至确认停止耗时 1.050 秒，启动至健康耗时 18.349 秒，停机请求至健康共 19.399 秒。健康至退出耗时 531 毫秒。点击停止后，驱动于 259 毫秒返回，界面于 271 毫秒完成。测试收到 3 条消息，连接事件 1 次、重连事件 0 次。真实重试分支的事件发出情况仍未观察到。专属容器、网络和 3 个卷均已清理。镜像 ID 见[持续读取专项](#25-kafka-持续读取专项)。

### 复现条件与命令

无协议测试自行创建回环监听。空 Topic 和停启测试须由隔离协调程序先核对本机镜像、独占资源及回环端口，创建本轮专属测试环境。使用 [持续读取专项](#25-kafka-持续读取专项) 中的阶段目录和集群身份变量。协调程序须核对精确测试通过 1 项，并清理本轮资源。不要连接业务 Broker。

以下停启命令还须由协调程序处理 `ready_stop` 和 `restarted` 阶段标记。先核对专属容器停止，再核对同一容器恢复健康。

```sh
rustup run stable rustc -Vv
cargo +stable test --locked --offline -p operlith-infra-kafka \
  --features cmake-build --test tail_connection_proof \
  no_protocol_response_does_not_report_connected -- --exact --test-threads=1
cargo +stable test --locked --offline -p operlith-infra-kafka \
  --features cmake-build --test kafka_tail_recovery \
  empty_topic_confirms_connection_without_waiting_for_messages \
  -- --ignored --exact --nocapture --test-threads=1
cargo +stable test --locked --offline -p operlith-tool-kafka --lib \
  tests::visual_live_tail_tests::kafka_view_keeps_same_tail_after_broker_restart \
  -- --ignored --exact --nocapture --test-threads=1
```

Kafka 工具包常规测试 71 项通过、0 项失败、8 项忽略。格式、尺寸和日志检查、全目标检查、严格 Clippy 与锁定构建通过。全仓 `cargo test-all` 共 127 组，3,489 项通过、0 项失败、85 项忽略。两项真实服务测试单独执行，不计入常规通过数。空 Topic 和停启测试不验证消息交付保证、所有认证权限或原生窗口。此前停启恢复的真实证据见[视图实服专项](#25-kafka-视图实服专项)。

## 25 Kafka 历史分页专项

父提交为 `3ca8c6c5`，候选源码树为 `648d24500496e669396a6112d1a7e336ba80aa4e`。使用 macOS ARM64、Rust stable 1.101.0 和专属 Apache Kafka 4.0.0。镜像 ID 为 `sha256:3f7b939115cd4872e9cee9369d80bd69712fde55f9902f46d793f64848dedc75`。

测试核对专属集群 ID 后，在独立 Topic 的单个分区写入 101 条消息。生产并发上限为 4。离屏测试点击读取，使用起始偏移 0 和排他上界 101。视图收到全部消息后，测试滚动并选择第一页末行 99，核对详情。点击下一页后，旧选择清空。测试选择第二页唯一记录 100，核对详情，再点击上一页并核对选择清空和第一页末行。翻页期间读取请求总数始终为 1。

独立参考组在读取前提交偏移 0。测试在翻页结束后再次从 Broker 回读，偏移仍为 0。主仓回环端口为 63339，精确测试通过 1 项，Rust 耗时 5.81 秒。协调程序核对容器、卷和网络身份，结束后资源计数均为 0。测试只增加 tool-kafka 的 `rdkafka` 测试依赖，产品代码未变。

### 复现条件与命令

复用[持续读取专项](#25-kafka-持续读取专项)的独占 Compose 配置和本机身份检查。此项只启动 Broker 并保持健康，无需停启。协调程序核对 `desktop-linux`、镜像 ID、完整容器 ID、卷、网络与回环端口。不要连接业务 Broker。向测试设置 `OPERLITH_TEST_KAFKA_BOOTSTRAP=127.0.0.1:PORT`、`OPERLITH_TEST_KAFKA_CLUSTER_ID` 和 `OPERLITH_TEST_KAFKA_TAIL_STAGE`。阶段目录须为本轮私有目录，`identity` 保存本轮随机标识。

以下命令须由完成上述隔离和身份核对的程序执行。测试结束后核对精确测试结果与资源身份，再清理本轮专属资源。

```sh
rustup run stable rustc -Vv
cargo +stable test --locked --offline -p operlith-tool-kafka --lib \
  tests::visual_live_page_tests::kafka_view_pages_real_history_without_refetch \
  -- --ignored --exact --nocapture --test-threads=1
```

本项验证已加载结果的本地分页与详情选择。活跃消费组分页见下一节。消费组其他能力、其他可选端点移除、Connect、指标、原生窗口和跨平台仍待核验。

Kafka 工具包常规测试 70 项通过、0 项失败、3 项忽略。真实服务测试单独运行。格式、尺寸和日志检查、全目标编译检查、严格 Clippy 与锁定工作区构建均通过。全仓 `cargo test-all` 共 126 组，3,487 项通过、0 项失败、78 项忽略。

## 25 Kafka 活跃消费组专项

父提交为 `53f06452`，候选源码树为 `7c08b50a04f21d51bd5d2d44a2695cd93449ac20`。使用 macOS ARM64、Rust stable 1.101.0 和专属 Apache Kafka 4.0.0。镜像 ID 为 `sha256:3f7b939115cd4872e9cee9369d80bd69712fde55f9902f46d793f64848dedc75`。本项只增加测试代码，未修改依赖和产品代码。

测试核对专属集群 ID 后，在独立 Topic 的 51 个分区各写入一条消息。参考消费者加入专属组，关闭自动提交和自动存储，初始提交各分区偏移 0。测试保持该消费者轮询。GPUI 离屏测试点击刷新一次，核对组状态为 Stable，以及一个活跃成员的 51 个分区分配。各分区的已提交偏移为 0，末尾偏移为 1，Lag 为 1。

离屏测试点击下一页和上一页，核对分配与偏移详情。翻页未发起第二次读取消费组请求。独立参考客户端在浏览前后回读全部偏移，均为 0。测试停止并等待自有消费者线程退出。主仓回环端口为 49705，精确测试通过 1 项，Rust 耗时 3.90 秒。协调程序核对容器、卷和网络身份，清理后资源计数均为 0。

### 复现条件与命令

复用[持续读取专项](#25-kafka-持续读取专项)的独占 Compose 配置和身份检查。此项保持 Broker 健康，无需停启。协调程序核对本机 `desktop-linux`、镜像 ID、完整容器 ID、卷、网络和回环端口。不要使用业务 Broker。向测试设置 `OPERLITH_TEST_KAFKA_BOOTSTRAP=127.0.0.1:PORT`、`OPERLITH_TEST_KAFKA_CLUSTER_ID` 和 `OPERLITH_TEST_KAFKA_TAIL_STAGE`。私有阶段目录的 `identity` 保存本轮随机标识。

以下命令须由完成上述隔离和身份核对的程序执行。测试仅创建专属 Topic、初始提交参考组偏移并回读。测试结束后确认消费者已退出，再核对和清理本轮专属资源。

```sh
rustup run stable rustc -Vv
cargo +stable test --locked --offline -p operlith-tool-kafka --lib \
  tests::visual_live_group_tests::kafka_view_pages_active_consumer_group_without_committing \
  -- --ignored --exact --nocapture --test-threads=1
```

本项覆盖活跃组读取和本地分页。消费组其他能力、真实端点移除、Connect、指标、原生窗口和跨平台仍待验收。

Kafka 工具包常规测试 70 项通过、0 项失败、4 项忽略。真实服务测试单独运行。格式、尺寸和日志检查、全目标检查、严格 Clippy 与锁定工作区构建均通过。全仓 `cargo test-all` 共 126 组，3,487 项通过、0 项失败、79 项忽略。

## 25 Schema Registry 端点移除专项

父提交为 `b754e865`，源码树为 `b1b46ea9bffc4e76f6c97b98453a01df4c67fd83`。使用 macOS ARM64 和 Rust stable 1.101.0。主仓通过专属 Docker HTTP 合成服务运行 GPUI 离屏测试。回环端口为 51383，缓存 Linux/ARM64 镜像 ID 为 `sha256:229667bebb0fadc43c20f0928b28a8e98b3cf0bd7608f9a7f6f3152ec03548ac`。精确测试通过 1 项，耗时 0.15 秒。容器、网络和卷均已清理。

真实 HTTP 驱动先读取 Subject、版本和详情。第二次 Subject 请求到达服务端后暂缓返回。点击连接设置时，取消信号尚未发出。清空地址并保存后，只有 Schema Registry 地址和凭据被清除。测试比较完整配置，确认其他字段不变。界面发出取消信号，更新请求代次，清空旧列表与详情，并隐藏页签。

测试随后放行旧响应，等待驱动返回。旧结果没有回填。再次尝试导航和刷新后，服务计数仍为 Subject 请求 2 次、版本与详情请求共 2 次。服务端连接何时关闭仍待测。

此专项范围为真实 HTTP 驱动、合成响应、`FakeKafkaDriver` 和内存 `ProfileStorage`。真实 Registry 的版本选择见[版本专项](#25-真实-schema-registry-版本专项)。本项未验证 Connect、指标、原生窗口或跨平台。

### 复现条件与命令

使用 macOS ARM64 的 Docker Desktop `desktop-linux` 本机 socket。先在本机缓存上述镜像。脚本核对镜像 ID，禁止拉取镜像，并创建独占 Compose 项目。服务只映射随机回环端口，以只读方式挂载测试脚本。脚本核对身份和健康状态，运行精确测试并清理专属资源。见[复现脚本](../../../scripts/kafka-test/run-schema-endpoint-removal.py)。

```sh
rustup run stable rustc -Vv
python3 -B scripts/kafka-test/run-schema-endpoint-removal.py \
  --target-dir "$PWD/target/schema-endpoint-removal"
```

前两次归档测试分别因测试进程未安装 TLS 加密提供程序、放行响应缺少测试身份而失败。现已修正测试环境。生产代码未变。主仓两份 Python 脚本语法检查、格式、尺寸和日志检查、全目标检查、严格 Clippy 与锁定构建均通过。Kafka 工具包常规测试 70 项通过、0 项失败、5 项忽略。全仓 `cargo test-all` 共 126 组，3,487 项通过、0 项失败、80 项忽略。

## 25 Kafka Connect 状态专项

父提交为 `9f4eda51`，代码树为 `6c50421eaa6cea4b4a6ed7f0479758881ba3aaba`。使用 macOS ARM64 和 Rust stable 1.101.0。专属 Apache Kafka/Connect 4.0.0 使用同一 Linux/ARM64 缓存镜像，ID 为 `sha256:3f7b939115cd4872e9cee9369d80bd69712fde55f9902f46d793f64848dedc75`。主仓回环端口为 53278 和 53279。精确测试 1 项通过，耗时 2.86 秒。专属容器、网络、6 个卷和私有目录均已清理。

协调程序创建本轮专属 MirrorHeartbeatConnector。它独立读取 REST 状态，确认连接器和 Task 0 运行后，暂停连接器并等待两者进入 PAUSED，再恢复并等待两者进入 RUNNING。GPUI 使用真实 Connect HTTP 驱动点击页签、刷新和选择连接器。测试核对连接器类型、状态、Worker、Task 0 和 Worker，并确认刷新后选择保持。最后一次请求已完成，测试进程正常退出。

首次归档使用内部网络。容器内健康检查通过后，宿主访问回环端口被拒绝，测试尚未启动。改用每轮独占的普通 bridge 和两个回环映射后，宿主握手及实测通过。普通 bridge 不保证阻断外连。协调程序只配置本轮 Broker 和 Connect，连接器的源与目标均指向该 Broker。

本项验证应用只读请求和界面状态。测试没有验证在途取消、服务端角色权限、Basic Auth 或真实 Kafka 元数据界面。原生窗口和跨平台仍待验收。

### 复现条件与命令

使用本机 `desktop-linux` socket 和上述缓存镜像。临时协调程序创建独占 Compose 项目、随机 KRaft ID、两个回环端口和带本轮标签的卷。启动时禁止拉取镜像。它核对容器、网络、卷、端口和挂载，清理前再次核对身份。

测试接收 `OPERLITH_TEST_KAFKA_BOOTSTRAP`、`OPERLITH_TEST_KAFKA_CONNECT_ADDR`、`OPERLITH_TEST_KAFKA_CLUSTER_ID` 和 `OPERLITH_TEST_KAFKA_CONNECT_STAGE`。私有阶段目录含 `identity`。测试写入 `running_ready` 后，协调程序暂停连接器并写入 `paused`。测试核对暂停状态后写入 `paused_ready`。协调程序恢复连接器并写入 `resumed`。测试核对最终状态后退出。

本机归档协调程序位于 `target/c1-acceptance/5372d56d.O0Jalc/kafka-connect-ui-proposal/run_kafka_connect_ui.py`。该文件属于本机验收记录，未纳入源码。复现时需先取得该程序，并指定要测试的源码目录。

```sh
rustup run stable rustc -Vv
cargo +stable test --locked --offline -p operlith-tool-kafka --lib \
  tests::visual_live_connect_tests::kafka_connect_view_reads_real_connector_state_changes \
  -- --ignored --exact --nocapture --test-threads=1
```

精确测试需要协调程序提供上述变量和阶段标记。可在本机使用以下命令启动独占环境，替换 `--source-root` 即可复测其他候选。不要将变量指向业务集群。

```sh
python3 -B target/c1-acceptance/5372d56d.O0Jalc/kafka-connect-ui-proposal/run_kafka_connect_ui.py \
  --source-root "$PWD" --target-dir "$PWD/target/kafka-connect-ui"
```

Kafka 工具包常规测试 70 项通过、0 项失败、6 项忽略。精确实服测试单独运行。格式、尺寸和日志检查、全目标检查、严格 Clippy 与锁定构建均通过。全仓 `cargo test-all` 共 126 组，3,487 项通过、0 项失败、82 项忽略。

## 25 真实 Schema Registry 版本专项

父提交为 `1532d7b6`，代码树为 `2a05a5c971bb41ef7f8decf84a8ee6d98f99fffa`。使用 macOS ARM64 和 Rust stable 1.101.0。专属 Apache Kafka 4.0.0 的 Linux/ARM64 镜像 ID 为 `sha256:3f7b939115cd4872e9cee9369d80bd69712fde55f9902f46d793f64848dedc75`。cp-schema-registry 8.3.1 镜像 ID 为 `sha256:f0cfd047a839c1ace54d93b92e3459f0d03dc3b5c9db1192a2246fd79b4f44c4`。

协调程序创建独占普通 bridge、带本轮标签的三个 Kafka 卷和 Registry 临时内存挂载。两个服务只向宿主发布回环端口。它只对本轮随机 Subject 设置兼容性为 `NONE`，再注册两版合成 JSON Schema。主仓 Registry 回环端口为 53729，精确测试 1 项通过，耗时 0.21 秒。专属容器、网络和卷均已清理。

GPUI 通过真实 Registry HTTP 驱动读取 Subject 和版本。选中后核对默认第 2 版，再切换到第 1 版和第 2 版。测试检查选中项、版本号、ID、类型与 JSON 内容。通过配置页移除地址并保存后，旧列表、版本和详情选择清空。重新配置后，视图读取列表，不复用旧选择。再次点击 Subject 后才加载详情。协调程序在测试前后独立回读两版，确认内容与 ID 不变。

KafkaService 的 Broker 元数据使用 `FakeKafkaDriver`。真实 Kafka 为 Registry 提供存储。本项不证明 Kafka 元数据界面、原生窗口或跨平台通过。合成 HTTP 在途取消见[端点移除专项](#25-schema-registry-端点移除专项)。

### 复现条件与命令

使用 macOS ARM64 的 Docker Desktop `desktop-linux` 本机 socket，并预先缓存上述镜像。脚本核对镜像 ID，禁止拉取镜像。它核对专属容器、网络、卷的标签、挂载和端口。清理前再次核对卷没有其他容器使用。见[复现脚本](../../../scripts/kafka-test/run-real-schema-registry-ui.py)。

```sh
rustup run stable rustc -Vv
python3 -B scripts/kafka-test/run-real-schema-registry-ui.py \
  --target-dir "$PWD/target/real-schema-registry-ui"
```

归档首次运行在 Kafka 健康检查阶段失败，尚未进入预置或界面测试。改用已验证的 KRaft 监听、命名卷和健康检查配置后，Kafka 与 Registry 健康。第二版注册返回 HTTP 409。按仓库已有预置步骤仅设置本轮 Subject 的兼容性后，注册与实测通过。未修改 Registry 全局配置。

主仓 Kafka 工具包常规测试 70 项通过、0 项失败、7 项忽略。真实服务测试单独通过 1 项，不计入常规通过数。格式、尺寸和日志检查、全目标检查、严格 Clippy、锁定构建与 Python 语法检查均通过。全仓 `cargo test-all` 共 126 组，3,487 项通过、0 项失败、83 项忽略。

## 25 Broker JMX 指标专项

主仓父提交为 `59834e5c`，测试与复现源码树为 `961c54ce487fc8d1c9c0a9c090dda376097043d2`。使用 macOS ARM64 和 Rust stable 1.101.0。协调程序使用本机缓存的 Apache Kafka 4.0.0 和 `ramag-kafka-jmx-exporter:1.6.0` 的 Linux/ARM64 镜像。镜像 ID 分别为 `sha256:3f7b939115cd4872e9cee9369d80bd69712fde55f9902f46d793f64848dedc75` 和 `sha256:ef5210733e90d243ec84bd974581830c9497a6b93c5f7d1e0f063b44636c4bfc`。

真实 Exporter 在无凭据时返回 HTTP 401，GPUI 显示 `PermissionDenied`。测试通过配置页保存本轮合成 Basic 凭据后，真实 Prometheus HTTP 驱动读取 CPU、内存、磁盘和请求延迟，界面显示 `Ready`。停止专属 Broker 后，Exporter 继续返回 HTTP 200，且 `jmx_scrape_error=1`。界面刷新后显示 `CollectionFailed`。启动同一 Broker 并确认采集恢复后，界面再次显示 `Ready`。

Broker 元数据使用 `FakeKafkaDriver`，指标请求使用真实驱动。此项未验证真实 HTTP 403、原生窗口、其他平台或生产遥测。任务 25 的其他请求场景仍须按主计划验收。

### 复现条件与命令

使用本机 Docker Desktop 的 `desktop-linux` 和上述缓存镜像。见[协调程序](../../../scripts/kafka-test/run-jmx-ui-evidence.py)。程序禁止拉取镜像，只向回环地址发布随机端口。每轮建立独占普通 bridge 和三个命名 Kafka 卷，核对容器、网络、卷的身份与使用情况。Exporter 配置只读挂载，凭据在本轮生成。清理前再次核对资源归属。

```sh
rustup run stable rustc -Vv
python3 -B scripts/kafka-test/run-jmx-ui-evidence.py \
  --source-root "$(pwd -P)" --target-dir "$(pwd -P)/target/kafka-jmx-ui"
```

主仓精确 GPUI 测试通过 1 项，Rust 耗时 51.82 秒，协调程序总耗时 66.227 秒。专属资源和私有目录均已清理。Kafka 工具包常规测试 70 项通过、0 项失败、8 项忽略。格式、源码规模、日志、全目标检查、严格 Clippy、锁定构建和脚本语法检查均通过。全仓 `cargo test-all` 共 126 组，3,487 项通过、0 项失败、84 项忽略。真实服务测试单独运行。

## 26 MQTT 断线与手动重订专项

父提交为 `99a0c77b`，测试与复现源码树为 `3b99eba17692d192d353abc4f5b5bf32afbdc3c6`。本项核对 Broker 断线后动态订阅行的状态和手动重订入口。原生窗口、跨平台、权限与完整矩阵仍待验收。任务 35 需在汇合候选上复验这些行为。

两个确定性 GPUI 离屏测试先复现问题，再验证修复。动态新增的 B 原先在传输结束后仍显示 `Subscribed`，点击后订阅调用总数仍为 1。修复后 B 变为 `Pending`，点击后调用总数为 2。另一个测试按 A 收到 SubAck、B 明确拒绝、C 待确认、随后传输报网络错误的顺序投递状态。旧实现将 A 留为已订阅。修复后 A 变为 `Pending`，B 保留 Broker 拒绝原因，C 保留连接错误。

传输结束时，界面按当前订阅行收口，不再只处理启动时的过滤器。点击重订前核对会话运行状态。结束前处理已到达的订阅状态，保留明确拒绝原因。请求代次和配置检查继续阻止旧会话更新新状态。重订由用户点击发起，不承诺自动重连。

本机隔离 Mosquitto 2.0.20 使用 `linux/arm64` 镜像 `sha256:21421af7b32bf9ce508e9090c8eb13bb81f410ca778dc205506180a6f862d0eb`。归档精确实服测试通过 1 项，Rust 耗时 3.39 秒。主仓复跑通过 1 项，回环端口为 54101，Rust 耗时 3.59 秒，进程退出码为 0。MQTT 3.1.1 和 5 均收到 SubAck，停机后均返回 Network 错误。手动重新订阅后均收到新消息，并正常取消退出。协调程序核对同一 Broker 容器停止、恢复健康和身份不变。主仓五文件 SHA 在运行前后一致，专属容器、网络和卷均已清理。

### 复现条件与命令

使用本机 Docker Desktop 的 `desktop-linux` 和已缓存的上述镜像。每轮新建独占 Compose 项目，禁止拉取镜像。服务使用 `restart: unless-stopped`，只将容器 1883 端口映射至随机回环端口。专属 `mosquitto.conf` 以只读方式挂载，内容为下列三行。数据和日志目录使用临时内存文件系统。

```conf
listener 1883
allow_anonymous true
persistence false
```

健康检查连接本轮 Broker 并读取 `$SYS/broker/version`。协调程序先核对完整容器 ID、专属标签、镜像、端口、挂载和网络。测试进程取得两种协议的 SubAck 后写入 `ready`。协调程序核对身份后停止服务，确认停止并等待测试写入 `disconnected`。随后用原容器启动，确认健康与身份不变，再写入 `online`。测试手动建立新订阅，核对新消息和取消。所有阶段均有超时。清理前再次核对身份，只清理本轮资源。无法确认归属时停止清理。

以下实服命令需要上述协调程序。它设置 `OPERLITH_TEST_MQTT_PORT` 为回环端口数字，设置 `OPERLITH_TEST_MQTT_RECONNECT_DIR` 为本轮私有阶段目录。测试和协调程序通过该目录交换标记。单独设置地址无法验证停启过程。

```sh
rustup run stable rustc -Vv
cargo +stable test --locked --offline -p operlith-tool-mqtt --lib \
  visual_subscription_reconnect_tests -- --test-threads=1
cargo +stable test --locked --offline -p operlith-infra-mqtt \
  --features native --test docker_reconnect \
  docker_mosquitto_disconnect_and_manual_resubscribe_on_live_service \
  -- --ignored --exact --nocapture --test-threads=1
```

主仓工具包测试 37 项通过。新增离屏测试 2 项通过。MQTT 基础设施库启用 `native` 后 17 项通过、1 项忽略。特性全目标严格 Clippy、工作区格式、尺寸和日志检查、全目标检查、严格 Clippy 与锁定构建均通过。全仓 `cargo test-all` 共 124 组，3,485 项通过、0 项失败、70 项忽略。新增实服测试不计入常规通过数，已单独精确运行。未设置隔离目录时，精确运行明确失败。构建仍有既有的 block 0.1.6 和 Apple ld 提示。

## 26 MQTT 5 视图停启专项

主仓父提交为 `547ccd53`，测试与复现源码树为 `392ca689c37ad3911b362b462f03a89185e1e824`。本项使用 macOS ARM64、Rust stable 1.101.0 和 GPUI 离屏窗口。真实 Broker 为本机缓存的 Mosquitto 2.0.20，Linux/ARM64 镜像 ID 为 `sha256:21421af7b32bf9ce508e9090c8eb13bb81f410ca778dc205506180a6f862d0eb`。

测试在同一视图中打开订阅页，添加本轮主题并点击行按钮。收到真实订阅确认后，独立发布客户端发送首条合成消息。协调程序停止专属 Broker。视图等待原订阅任务结束，行状态回到 `Pending`，已收到的消息仍在时间线中。协调程序启动同一容器并核对健康。测试点击行按钮重新订阅，确认新请求代次和空时间线，再发布并核对后续消息。主动停止后，测试等待任务结束并释放视图。

主仓精确测试通过 1 项，Rust 耗时 3.55 秒，回环端口为 62225。协调程序核对完整容器身份、镜像、网络、挂载和回环绑定。停启使用同一容器。专属容器、网络和卷清理后计数均为 0。此项只覆盖 MQTT 5 的离屏视图。MQTT 3.1.1 的真实驱动证据见[断线与手动重订专项](#26-mqtt-断线与手动重订专项)。原生窗口、MQTT 3.1.1 视图和跨平台仍待验收。

### 复现条件与命令

使用本机 Docker Desktop 的 `desktop-linux` 和上述缓存镜像。脚本禁止拉取镜像。每轮创建独占 Compose 项目、随机回环端口和只读配置。脚本在每次停启前后检查容器身份，清理前再次核对归属。见[协调程序](../../../scripts/mqtt-test/run-ui-reconnect.py)。

```sh
rustup run stable rustc -Vv
python3 -B scripts/mqtt-test/run-ui-reconnect.py \
  --target-dir "$(pwd -P)/target/mqtt-ui-reconnect-build"
```

主仓格式、尺寸和日志检查、全目标检查、严格 Clippy、锁定工作区构建、Python 语法和脚本帮助检查均通过。全仓 `cargo test-all` 共 128 组，3,490 项通过、0 项失败、91 项忽略。MQTT 工具包常规测试 37 项通过、0 项失败、1 项忽略。真实服务测试由协调程序单独运行，不计入常规通过数。任务 35 需在汇合候选上复验视图停启与手动重订。

## 26 MQTT 订阅权限专项

主仓候选的父提交为 `c0ed72f0`，源码树为 `879688a11aa7edd87016de20195b9d78900d2454`。使用 macOS ARM64 和 Rust stable 1.101.0。主仓通过实验脚本运行精确测试 1 项，耗时 0.76 秒。回环端口为 61639。Mosquitto 2.0.20 使用 Linux/ARM64 缓存镜像 `sha256:21421af7b32bf9ce508e9090c8eb13bb81f410ca778dc205506180a6f862d0eb`。专属容器、网络和卷均已清理。

测试用只读 Dynamic Security 配置设置合成匿名角色。角色允许正主题过滤器，拒绝负主题过滤器。真实驱动收到 MQTT 5 的 `NotAuthorized` 和 MQTT 3.1.1 的通用 `Failure`，并将对应订阅标为 `Rejected`。同一会话仍收到正主题消息，负主题消息未进入该订阅结果。两种协议的订阅任务取消后均完成 `join`。

独立发布端使用 QoS 1，测试核对发布回执。该候选的驱动尚未向调用者返回 MQTT 5 的 PubAck 原因，本项没有核验发布拒绝原因。此项只覆盖真实驱动的订阅阶段。发布拒绝修复见[发布拒绝专项](#26-mqtt-5-发布拒绝专项)。该候选未核对权限管理、原生窗口和跨平台。

归档首次启动时，镜像声明的两个匿名卷使资源核验失败。核对容器和卷的独占关系后清理。脚本随后用临时内存文件系统覆盖 `/mosquitto/data` 和 `/mosquitto/log`，并核对挂载类型和归属。复跑通过。

### 复现条件与命令

使用本机 Docker Desktop 的 ARM64 引擎和已缓存的上述镜像。脚本创建随机独占 Compose 项目，只开放随机 `127.0.0.1` 端口。脚本禁用镜像拉取，挂载只读合成配置。测试结束后核对并清理本轮容器、网络和卷。日志保存在工作区忽略的 `target/mqtt-acl-evidence/`。

```sh
rustup run stable rustc -Vv
python3 -B -c 'import ast, pathlib; ast.parse(pathlib.Path("scripts/mqtt-test/run_acl.py").read_text())'
cargo +stable clippy --offline --locked -p operlith-infra-mqtt --features native --all-targets -- -D warnings
python3 -B scripts/mqtt-test/run_acl.py --target-dir "$(pwd -P)/target/mqtt-acl-build"
```

脚本运行 `docker_mosquitto_rejects_unauthorized_subscriptions`，要求精确结果为 1 项通过。MQTT 基础设施库启用 `native` 后 17 项通过、0 项失败、1 项忽略。新增实服测试单独运行。格式、严格 Clippy 和 Python 语法检查通过。

候选全仓 `cargo test-all` 共 128 套件，3,490 项通过、0 项失败、90 项忽略。忽略的实服测试不计入常规通过数。构建仍有既有的 block 0.1.6 未来兼容提示和 Apple ld 提示。上述结果适用于本轮候选和本机环境。

## 26 MQTT 5 发布拒绝专项

主仓父提交为 `ada10f93`，源码树为 `7705d3ac7f2a364ade0fc7b2ce3b55cbc7059e45`。使用 macOS ARM64、Rust stable 1.101.0 和本机 Mosquitto 2.0.20。镜像 ID 与[订阅权限专项](#26-mqtt-订阅权限专项)一致。

基线红例耗时 15.02 秒。独立 MQTT 客户端确认 Broker 的 `PUBACK` 和 `PUBREC` 均返回 `NotAuthorized`。旧驱动对这两种拒绝分别返回成功和超时。修复后，MQTT 5 驱动读取拒绝原因，返回不可重试的 `PermissionDenied`。授权发布仍成功。单元测试核对 `NoMatchingSubscribers` 可接受，其他负回执映射为 `Protocol`。QoS 2 收到成功 `PUBREC` 后继续等待 `PUBCOMP`。

主仓真实发布专项通过 1 项，耗时 0.02 秒，回环端口为 62687。同候选的默认订阅权限专项通过 1 项，耗时 0.76 秒，端口为 62715。GPUI 视图停启专项通过 1 项，耗时 3.70 秒，端口为 62744。各轮专属容器、网络和卷清理后计数均为 0。发布拒绝的真实测试覆盖 MQTT 5 QoS 1 和 QoS 2。QoS 0 没有发布回执。MQTT 3.1.1 的发布回执不携带拒绝原因，服务端可按正常 QoS 确认或关闭连接。见 [OASIS MQTT 3.1.1 第 3.3.4 至 3.3.5 节](https://docs.oasis-open.org/mqtt/mqtt/v3.1.1/os/mqtt-v3.1.1-os.html)。该候选未覆盖管理权限、原生窗口和跨平台。

### 复现条件与命令

使用本机 Docker Desktop 的 `desktop-linux` 和上述缓存镜像。协调程序每轮创建独占项目和随机回环端口，禁止拉取镜像。发布和订阅权限测试分别运行，视图停启测试使用独立 Broker。脚本核对资源身份并清理本轮资源。

```sh
rustup run stable rustc -Vv
python3 -B scripts/mqtt-test/run_acl.py --case publish-rejection \
  --target-dir "$(pwd -P)/target/mqtt-acl-build"
python3 -B scripts/mqtt-test/run_acl.py \
  --target-dir "$(pwd -P)/target/mqtt-acl-build"
python3 -B scripts/mqtt-test/run-ui-reconnect.py \
  --target-dir "$(pwd -P)/target/mqtt-ui-reconnect-build"
```

MQTT 基础设施库启用 `native` 后 18 项通过、0 项失败、1 项忽略。格式、尺寸和日志检查、全目标检查、严格 Clippy、锁定构建与 Python 语法检查均通过。全仓 `cargo test-all` 共 129 组，3,491 项通过、0 项失败、92 项忽略。真实测试单独运行。构建仍有 Apple ld `__eh_frame` 和 block v0.1.6 的既有提示。任务 35 需在汇合候选上复验发布拒绝、订阅权限和视图停启。

## 26 MQTT 持续背压取消专项

主仓父提交为 `9f4587e6`，源码树为 `3d6f776b6da8e48bc2dc070171f613b50bcb500d`。使用 macOS ARM64、Rust stable 1.101.0 和本机 Mosquitto 2.0.20。镜像 ID 与[订阅权限专项](#26-mqtt-订阅权限专项)一致。

测试分别为 MQTT 5 和 3.1.1 等待真实订阅确认，再用独立客户端以 QoS 1 发布合成消息。受控接收端至少两次收到同一消息并返回 `Backpressured`，没有接受消息。测试在订阅仍运行时发出取消，两种协议的订阅线程均在两秒内完成 `join`。本项验证持续背压时的取消行为，不测吞吐量或原生界面。

主仓精确测试通过 1 项，Rust 耗时 0.15 秒，回环端口为 63387。同候选的默认订阅权限专项通过 1 项，耗时 0.76 秒，端口为 63396。发布拒绝专项通过 1 项，耗时 0.02 秒，端口为 63424。三轮专属容器、网络和卷均已清理。

### 复现条件与命令

使用本机 Docker Desktop 的 `desktop-linux` 和上述缓存镜像。协调程序每轮创建独占项目和随机回环端口，禁止拉取镜像，核对并清理本轮资源。

```sh
rustup run stable rustc -Vv
python3 -B scripts/mqtt-test/run_acl.py --case backpressure-cancel \
  --target-dir "$(pwd -P)/target/mqtt-acl-build"
python3 -B scripts/mqtt-test/run_acl.py \
  --target-dir "$(pwd -P)/target/mqtt-acl-build"
python3 -B scripts/mqtt-test/run_acl.py --case publish-rejection \
  --target-dir "$(pwd -P)/target/mqtt-acl-build"
```

格式、尺寸和日志检查、全目标检查、严格 Clippy、锁定构建、Python 语法和脚本帮助检查均通过。MQTT 基础设施库启用 `native` 后 18 项通过、0 项失败、1 项忽略。全仓 `cargo test-all` 共 130 组，3,491 项通过、0 项失败、93 项忽略。新增真实测试单独运行，不计入常规通过数。构建仍有 Apple ld `__eh_frame` 和 block v0.1.6 的既有提示。该候选未覆盖管理权限、原生窗口和跨平台。任务 35 需在汇合候选上复验持续背压取消、发布拒绝和订阅权限。

## 26 MQTT 5 管理读取发布拒绝专项

主仓父提交为 `11932f63`，源码树为 `5df20fabc51b961c21fa5d0b52fb44c7b977dc94`。使用 macOS ARM64、Rust stable 1.101.0 和 Mosquitto 2.0.20。镜像 ID 与[订阅权限专项](#26-mqtt-订阅权限专项)一致。

归档红例中，授权角色通过 `MqttService` 读出预置客户端、组和角色。受限角色连接和订阅均成功，独立 MQTT 客户端收到 `PUBACK` 的 `NotAuthorized`。旧产品等待约 15,005 毫秒后返回超时。管理请求复用现有的 MQTT 5 发布回执分类后，产品返回不可重试的 `PermissionDenied`。主仓本次观察此结果用时 1 毫秒。

主仓精确测试通过 1 项，Rust 耗时 0.15 秒。两个独立 Broker 的回环端口为 65507 和 65510。发布拒绝专项再次通过 1 项，耗时 0.02 秒，端口为 65527。默认订阅权限专项通过 1 项，耗时 0.77 秒，端口为 49154。各轮专属资源均已清理。本项覆盖 MQTT 5 管理读取请求的发布拒绝。该候选未覆盖管理写入、拒绝订阅响应主题、MQTT 3.1.1 管理、原生窗口和跨平台。

### 复现条件与命令

使用本机 Docker Desktop 的 ARM64 引擎和上述缓存镜像。协调程序创建两个独立项目，分别配置允许和拒绝管理请求发布的合成角色。脚本使用随机回环端口，禁止拉取镜像，并核对和清理本轮资源。

```sh
rustup run stable rustc -Vv
python3 -B scripts/mqtt-test/run_management_read.py \
  --target-dir "$(pwd -P)/target/mqtt-management-read-build"
python3 -B scripts/mqtt-test/run_acl.py --case publish-rejection \
  --target-dir "$(pwd -P)/target/mqtt-acl-build"
python3 -B scripts/mqtt-test/run_acl.py \
  --target-dir "$(pwd -P)/target/mqtt-acl-build"
```

格式、尺寸和日志检查、全目标检查、严格 Clippy、锁定构建、Python 语法和脚本帮助检查均通过。MQTT 基础设施库启用 `native` 后 18 项通过、0 项失败、1 项忽略。包全目标严格 Clippy 通过。全仓 `cargo test-all` 共 131 套件，3,492 项通过、0 项失败、95 项忽略。真实测试单独运行。构建仍有 Apple ld `__eh_frame` 和 block v0.1.6 的既有提示。任务 35 需在汇合候选上复验管理读取发布拒绝。

## 26 MQTT 管理响应订阅拒绝专项

主仓基线为 `00d3b537`，冻结代码树为 `44f82973261616a8d16bcdca23abb03e3391dc4d`。使用 macOS ARM64、Rust stable 1.101.0、Docker Desktop Engine 29.10.1 Linux ARM64 和 Mosquitto 2.0.20。缓存镜像 ID 与[订阅权限专项](#26-mqtt-订阅权限专项)一致。

独占 Compose 服务使用随机回环端口和合成匿名控制角色。测试只发送合法的只读 list 请求。独立 MQTT 客户端确认连接成功。响应主题的 MQTT 5 `SubAck` 为 `NotAuthorized`。MQTT 3.1.1 返回通用 `Failure`，回执本身不提供权限拒绝原因。见 [OASIS MQTT 5.0](https://docs.oasis-open.org/mqtt/mqtt/v5.0/mqtt-v5.0.html) 和 [OASIS MQTT 3.1.1](https://docs.oasis-open.org/mqtt/mqtt/v3.1.1/mqtt-v3.1.1.html)。

归档红例 1 项失败、0 项通过。旧代码在 MQTT 5 和 3.1.1 分别等待约 15,005 和 15,003 毫秒后返回 `Timeout`。真实 Broker 的允许控制发布计数为 3/3，拒绝场景两协议各发布了 1 次。红例日志未记录端口。修复在发送 `SUBSCRIBE` 后关联回执包 ID，核对单项成功码后才发布管理请求。MQTT 5 明确拒绝返回不可重试的 `PermissionDenied`。3.1.1 的通用失败返回不可重试的 `Protocol`。

主仓响应订阅专项在端口 63287 和 63290 通过 1/1，耗时 0.31 秒。本轮 MQTT 5 返回权限拒绝用时 3 ms，3.1.1 返回协议错误用时 1 ms。两者均不可重试。独立协议回执与归档一致。脚本按合成客户端 ID 和控制主题统计 Broker 日志。允许发布计数为 3/3，拒绝为 0/0。原 MQTT 5 管理请求发布拒绝在端口 63318 和 63320 通过 1/1，耗时 0.16 秒。常规 MQTT 5 发布拒绝在端口 63329 通过 1/1，耗时 0.02 秒。三轮专属容器、网络和卷均已清理。

MQTT 基础设施包启用 `native` 后，8 组测试共 21 项通过、0 项失败、7 项忽略。其中库测试为 19/0/1，自动集成测试为 2/0/0。真实 Broker 测试另行运行 3 项。native 全目标严格 Clippy、格式、尺寸和日志检查、全目标检查、锁定构建、Python 语法与帮助检查均通过。全仓 `cargo test-all` 共 131 组，3,496 项通过、0 项失败、102 项默认忽略。构建仍有 Apple `__eh_frame` 和 block v0.1.6 的既有提示。

### 复现条件与命令

使用本机 Docker Desktop 的 ARM64 引擎和上述缓存镜像。脚本创建两个独立回环 Broker，核对身份并清理资源。默认不传 `--case` 时运行原管理请求发布拒绝专项。

```sh
rustup run stable rustc -Vv
python3 -B scripts/mqtt-test/run_management_read.py --case response-subscription --target-dir "$PWD/target"
python3 -B scripts/mqtt-test/run_management_read.py --target-dir "$PWD/target"
python3 -B scripts/mqtt-test/run_acl.py --case publish-rejection --target-dir "$PWD/target"
```

该候选未覆盖管理写入、其他错误场景、原生窗口和跨平台。后续 Role 写入见[专项](#26-mqtt-role-写入与清空字段专项)。任务 35 需在汇合候选上复验。

## 26 MQTT Role 写入与清空字段专项

主仓基线为 `59b08b78`，冻结代码树为 `baaeb7f9c3cfdd4c424cc03a5dc71fa1af3e50c8`。使用 macOS ARM64、Rust stable 1.101.0、Docker Desktop Engine 29.10.1 Linux ARM64 和 Mosquitto 2.0.20。缓存镜像 ID 与[订阅权限专项](#26-mqtt-订阅权限专项)一致。

两个独占 Compose 项目使用随机回环端口。容器根目录和配置只读，仅私有合成状态目录可写。准备初试发现配置序列化改变了 ACL 顺序和空数组的表示。测试保留完整 ACL 语义及数量核对。

归档红例在端口 64472 和 64474 运行，0 项通过、1 项失败，耗时 0.20 秒。旧代码修改 Role 时，`text_name=None` 未清除旧名称。拒绝删除测试通过 1/1，Broker 控制发布为 0/0。

修复在修改已有 Role 时，对需清空的 `textname` 和 `textdescription` 发送空字符串。创建时的字段语义由单元测试核对。Mosquitto 2.0.20 的 `modifyRole` 只修改收到的字符串字段。见 [Mosquitto 2.0.20 源码](https://github.com/eclipse-mosquitto/mosquitto/blob/v2.0.20/plugins/dynamic-security/roles.c#L792)。

两种协议分别创建 Role、修改并清空名称、更新描述、替换一条 ACL、保留另一条，再删除 Role。每步独立读取 Broker 落盘状态，并核对其他角色、组和客户端未变。拒绝删除时，MQTT 5 返回 `PermissionDenied`，3.1.1 返回 `Protocol`。两者均不可重试。

归档最终测试在端口 64675 和 64678 运行。正例通过 1/1，耗时 0.46 秒。拒绝用例通过 1/1，耗时 0.01 秒。主仓在端口 64974 和 64991 运行。Role 写入通过 1/1，耗时 0.44 秒。拒绝删除通过 1/1，Rust 显示 0.00 秒。Broker 允许控制发布为 5/5，拒绝为 0/0。拒绝后目标及对照状态保持不变。

主仓默认订阅权限测试在端口 65118 通过 1/1，耗时 0.75 秒。管理响应订阅拒绝在端口 65128 和 65130 通过 1/1，耗时 0.29 秒，允许发布为 3/3，拒绝为 0/0。各轮专属容器、网络和卷均已清理。

Mosquitto 2.0.20 的本轮落盘配置未出现 `allowwildcardsubs` 字段。该候选未验证通配订阅开关的行为。后续验证见[通配订阅专项](#26-mqtt-role-通配订阅专项)。重启恢复、其他管理写入、原生窗口和跨平台仍待验收。任务 35 需在汇合候选上复验。

MQTT 包启用 `native` 后，8 组测试共 22 项通过、0 项失败、9 项忽略。其中库测试 20/0/1，普通集成测试 2/0/0。4 个真实用例另行运行并通过。Python 语法和帮助检查、格式、尺寸和日志检查、全目标检查、锁定构建、全仓及 MQTT native 全目标严格 Clippy 均通过。全仓 `cargo test-all` 共 131 组，3,497 项通过、0 项失败、104 项默认忽略。构建仍有 Apple `__eh_frame` 和 block v0.1.6 的既有提示。

### 复现条件与命令

使用本机 Docker Desktop 的 ARM64 引擎和上述缓存镜像。脚本核对项目、容器及挂载身份，使用合成状态并清理本轮资源。

```sh
rustup run stable rustc -Vv
python3 -B scripts/mqtt-test/run_role_write.py --target-dir "$PWD/target"
```

## 26 MQTT Role 通配订阅专项

主仓基线为 `68b741d1`。上次实测代码树为 `8fa70ca965b8ff37cd793c4ec495fa519926cb5c`。本次最终代码树为 `db915b6d401e93ee887b178cb30e28a472a81d1d`。使用 macOS ARM64、Rust stable 1.101.0、Docker Desktop 29.10.1 Linux ARM64、Mosquitto 2.0.20 和 2.1.4-alpine。旧版镜像 ID 与[订阅权限专项](#26-mqtt-订阅权限专项)一致。新版使用 `eclipse-mosquitto@sha256:fa12172a051310efe5bcb7a6a11b77bd5faacb82cbacd7742aa758bf024fd8e4`。镜像来源见 [Docker Official Image](https://hub.docker.com/_/eclipse-mosquitto)。

最终树按职责拆分 MQTT 视图构造和本地 Broker 时间线测试，以满足单函数和文件长度限制。运行行为和测试断言保持不变。

MQTT `native` 驱动红例确认旧版缺少字段时，修改请求仍发送该字段。修复保留字段缺失状态，旧版不发送 `allowwildcardsubs`。协议字段测试分别核对单项读取和列表读取。新版核对默认值与显式值。

产品测试通过两种 MQTT 管理协议访问两个真实 Broker。2.0.20 的读取结果缺少该字段，修改时也省略。ACL 和其他角色、组、客户端保持。2.1.4 创建角色时采用默认 `true`，随后显式设为 `false`。修改描述时省略开关，值仍为 `false`。显式设为 `true` 后，通配订阅回执随开关变化。禁止时 MQTT 5 返回 `NotAuthorized`，3.1.1 返回通用 `Failure`。字面主题订阅仍获授权。独立回读落盘值和 ACL。

GPUI 离屏回归 1/1 通过，核对新角色默认值、显式禁止、旧版字段不可编辑，以及配置切换和删除后的状态。该测试使用受控管理驱动。首次产品实测发现 2.1.4 首次落盘会补齐种子角色的默认字段。修正测试初始数据后，保留对照状态比较。

上次树的协议字段与产品双版本实测均通过。最终树复验协议字段在端口 51960 和 51963 通过 1/1，耗时 0.29 秒。产品测试在端口 51974 和 51976 通过 1/1，耗时 3.39 秒。

旧 Role 写入测试通过 1/1，耗时 0.47 秒。拒绝删除测试通过 1/1，耗时 0.01 秒。两项端口为 52118 和 52120，允许控制发布为 5/5，拒绝为 0/0。各轮专属容器、网络和卷均已清理。

最终树的全仓 `cargo test-all` 共 132 组，3,500 项通过、0 项失败、106 项默认忽略。真实测试单独运行。工作区 `cargo check-all`、严格 `cargo clippy-all`、锁定构建、格式、尺寸和日志检查均通过。拆分文件的独立 rustfmt 检查、Python 语法和帮助检查通过。锁定构建仍有既有 Apple ld `__eh_frame` 和 block v0.1.6 提示。

### 复现条件与命令

使用本机 Docker Desktop ARM64 和上述缓存镜像。脚本核对镜像与专属资源身份。各专项分别运行，使用合成角色和客户端，结束后清理本轮资源。

```sh
rustup run stable rustc -Vv
python3 -B scripts/mqtt-test/run_role_wildcards.py --case wire --target-dir "$PWD/target"
python3 -B scripts/mqtt-test/run_role_wildcards.py --case product --target-dir "$PWD/target"
python3 -B scripts/mqtt-test/run_role_write.py --target-dir "$PWD/target"
```

本项未验原生窗口、跨平台、Broker 重启恢复和其他管理写入。任务 35 需在汇合候选上复验。

## 27 S3 挂载前缀专项

2026-12-30 主仓候选的父提交为 `51269fff`，源码树为 `7e8a793a84580bde7531b1c4906966a506ec2013`。使用 macOS ARM64 和 Rust stable 1.101.0。归档红例确认 S3 挂载未传入前缀，对象实际写到桶根。修复在 S3 驱动构建时传入挂载根路径。

主仓使用专属 RustFS 回环服务复验 1 项，耗时 0.03 秒。回环端口为 58055。ARM64 镜像为 `rustfs/rustfs:latest`，镜像 ID 为 `sha256:2b7ab5b97481d4670de29826b09999ec809ad94e1825cec39642023477742620`。服务语义版本未核验。

测试用两个前缀挂载写入同名相对键，核对两边的列表、内容和实际物理路径。同一挂载拒绝覆盖，另一挂载可创建。无前缀挂载可读写桶根。重复前缀路径明确返回不存在。应用配置定向测试确认前缀原样传递。桶删除返回 HTTP 204，复查桶列表为空。专属容器、网络和卷均已清理。

### 复现条件与命令

使用独占的本机 S3 兼容测试服务和专属桶。只绑定 `127.0.0.1`，使用本轮生成的合成凭据。测试前确认桶为空，结束后删除专属对象和桶并复核资源。测试需要设置 `OPERLITH_TEST_S3_PREFIX_PORT`、`OPERLITH_TEST_S3_PREFIX_BUCKET`、`OPERLITH_TEST_S3_PREFIX_ACCESS_KEY` 和 `OPERLITH_TEST_S3_PREFIX_SECRET_KEY`。缺少配置时测试明确失败。不要使用真实账号或将凭据写入日志。

```sh
rustup run stable rustc -Vv
cargo +stable test --offline --locked -p operlith-infra-object-storage \
  --test s3_mount_prefix s3_mount_prefixes_isolate_relative_keys_on_live_service \
  -- --ignored --exact --test-threads=1
cargo +stable test --offline --locked -p operlith-app --lib \
  usecases::object_storage_service::mounts::tests::s3_compatible_mount_uses_the_account_endpoint \
  -- --exact --test-threads=1
```

本项只验证本机 RustFS 的 S3 兼容路径和应用配置。历史误写到桶根的对象不会自动迁移。核对现有对象后，由用户决定是否单独迁移。COS、OSS、原生窗口和跨平台仍待验收。

主仓格式、尺寸和日志检查、全目标检查、严格 Clippy 与锁定构建均通过。全仓 `cargo test-all` 共 125 组，3,485 项通过、0 项失败、72 项忽略。应用配置定向测试 1 项通过，S3 库测试 7 项通过。缺少专属端口时，精确实服测试退出码为 101，并明确报告缺失变量。

## 27 S3 只读界面专项

主仓候选的父提交为 `95bcaa70`，代码树为 `238bcb9a71bf74de5688903ffe532e2742c32337`。使用 macOS ARM64 和 Rust stable 1.101.0。专属 RustFS 使用 Linux/ARM64 缓存镜像，ID 为 `sha256:2b7ab5b97481d4670de29826b09999ec809ad94e1825cec39642023477742620`。主仓回环端口为 52099。精确测试 1 项通过，耗时 0.07 秒。桶、容器、网络和卷均已清理。

测试先用可写的合成账号副本在 A、B 前缀写入同名对象，两者大小不同。首次归档实测将只读配置用于预置对象，驱动拒绝写入。修正后，浏览和删除检查仍使用只读配置。

离屏测试点击账号、挂载和对象行，再调用生产详情加载入口。列表仅显示 A 的相对键，详情返回该键及大小。上传按钮未显示，写入和删除能力均禁用。应用服务的删除请求返回 `Forbidden`，独立读取确认 A、B 两个对象仍存在。测试没有操作右键菜单，也没有验证服务端访问控制。COS、OSS、原生窗口和跨平台仍待验收。

### 复现条件与命令

沿用上一专项的独占 RustFS。设置 `OPERLITH_TEST_S3_PREFIX_PORT`、`OPERLITH_TEST_S3_PREFIX_BUCKET`、`OPERLITH_TEST_S3_PREFIX_ACCESS_KEY` 和 `OPERLITH_TEST_S3_PREFIX_SECRET_KEY`。端口必须指向本轮 `127.0.0.1` 服务，桶必须为空。仅使用本轮生成的合成凭据。测试会写入 `scope-a/item.txt` 和 `scope-b/item.txt`。结束后核对资源身份，再删除这两个对象和专属桶。不要将凭据写入仓库或日志。

```sh
rustup run stable rustc -Vv
cargo +stable test --offline --locked -p operlith-tool-object-storage --lib \
  views::render_test::live_browse_tests::read_only_mount_browses_real_s3_prefix_on_live_service \
  -- --ignored --exact --nocapture --test-threads=1
```

测试新增 `operlith-infra-object-storage` 开发依赖。锁文件只增加工具包对该依赖的引用，保留 Schema 测试依赖变更。

对象存储工具包常规测试 44 项通过、0 项失败、1 项忽略。精确实服测试已单独运行。格式、尺寸和日志检查、全目标检查、严格 Clippy 与锁定构建均通过。全仓 `cargo test-all` 共 126 组，3,487 项通过、0 项失败、81 项忽略。

## 27 S3 覆盖确认目标专项

主仓父提交为 `3115952a`，源码树为 `259668b6a5790082a2c2f56d55303979cdc147c8`。使用 macOS ARM64、Rust stable 1.101.0 和专属 RustFS。Linux/ARM64 缓存镜像 ID 为 `sha256:2b7ab5b97481d4670de29826b09999ec809ad94e1825cec39642023477742620`。

测试在 A、B 挂载的相同相对键写入不同内容。A 的真实 `Refuse` 上传返回 `Conflict` 后，测试才暂停结果交付。GPUI 离屏测试调用正式 `select_mount` 切到 B，未点击可见挂载行。释放 A 的冲突结果后，测试点击真实覆盖确认。独立驱动在冲突前后回读，确认覆盖前两边内容未变。覆盖完成后只有 A 的对象被替换，B 的内容不变，界面仍选中 B。

主仓精确测试通过 1 项，耗时 0.16 秒，回环端口为 64461。专属对象、桶、容器、卷和网络均已清理。测试仅使用隔离文件和合成身份。原生文件选择、可见挂载行切换、服务端访问控制、COS、OSS 和跨平台未覆盖。任务 35 需在汇合候选上复验。

### 复现条件与命令

沿用[S3 只读界面专项](#27-s3-只读界面专项)的专属环境变量 `OPERLITH_TEST_S3_PREFIX_PORT`、`OPERLITH_TEST_S3_PREFIX_BUCKET`、`OPERLITH_TEST_S3_PREFIX_ACCESS_KEY` 和 `OPERLITH_TEST_S3_PREFIX_SECRET_KEY`。每轮新建空桶，只绑定本机回环地址。使用合成凭据，结束后核对并清理专属对象、桶和资源。不要将凭据写入仓库或日志。

```sh
rustup run stable rustc -Vv
cargo +stable test --offline --locked -p operlith-tool-object-storage --lib \
  views::render_test::live_browse_tests::conflict_switch_tests::real_upload_conflict_keeps_original_mount_after_switch \
  -- --ignored --exact --nocapture --test-threads=1
cargo +stable clippy --offline --locked -p operlith-tool-object-storage --all-targets -- -D warnings
```

格式、尺寸和日志检查、全目标检查、工作区与对象存储工具包严格 Clippy、锁定构建均通过。对象存储工具包常规测试 44 项通过、0 项失败、2 项忽略。精确实服测试单独运行。全仓 `cargo test-all` 共 130 组，3,492 项通过、0 项失败、94 项忽略。构建仍有 Apple ld `__eh_frame` 和 block v0.1.6 的既有提示。

## 汇合边界

任务 10 至 13、22、23 和 24 的专项证据分别保留。任务 34 需要在实际合流候选上核对权限、取消、未知结果和独立回读。任务 35 需在汇合候选上纳入任务 24 的取消结果与旧回调检查、任务 25 的 Kafka 视图持续读取、历史分页、活跃消费组、Schema Registry 版本与端点移除及 Broker JMX 指标检查、任务 26 的 MQTT 断线状态、手动重订、订阅权限、发布拒绝、持续背压取消、管理读取发布拒绝、管理响应订阅拒绝、Role 写入及通配订阅检查，以及任务 27 的 S3 挂载前缀、只读浏览和覆盖确认目标检查。当前记录不表示整阶段、所有平台或 CI 已通过。
