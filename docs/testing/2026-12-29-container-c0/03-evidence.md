# 容器工作台设计的证据与验收

历史 C0 记录。下文的「本轮」均指 2026-12-29 对 `5372d56d` 的审计与测试。归档保留精简的关键输出，当前开发进度以[主线计划](../../01-development-plan.md)为准。

## 证据范围

本轮以 `5372d56d8f552ba408733d845183303e6cdfbc54` 为源码基线。原 C0 报告以 `352e4835b6758efa9af556b6867fc255430c4500` 为基线。两者之间有 35 个提交。针对容器驱动、Registry、容器领域实体、应用服务、架构文档及锁文件的差异检查未显示变更。容器界面及其测试有变更，开发计划新增布局验收记录。基线差异见 `git diff --stat 352e4835..5372d56d -- crates/operlith-infra-container-docker crates/operlith-infra-container-registry crates/operlith-domain/src/entities/container.rs crates/operlith-app/src/usecases/container_service.rs crates/operlith-tool-container docs/01-development-plan.md docs/02-architecture.md Cargo.lock`。远端只读核对时，`HEAD=origin/main=5372d56d`，无开放 PR。此核对不证明 CI 通过。

原证据包中的 [source-manifest.json](original/source-manifest.json) 列出 7 个固定仓库和 69 个文件，所有文件的原记录均标记 blob 标识匹配。这是原研究记录，不能据此声称本轮重新下载或复核了全部参考项目。原包四个文件的 SHA-256 检查通过。归档保留源码清单、实验和原输出，不保留个人交接说明。本轮核对 46 个 Operlith 原记录对应路径的本地 Git blob，其中 41 个未变，5 个已变。变化位于开发计划、容器视图及三个相关测试文件。见[基线与 blob 核对](records/verification.txt)。独立 Python 模型重跑 8 项通过，见[模型摘要](records/model.txt)。模型不运行 Operlith，也不证明真实引擎行为。

## 关键源码证据

| 问题 | 已观察事实 | 验证边界 |
| --- | --- | --- |
| 列表和分页 | `crates/operlith-infra-container-docker/src/lib.rs` 的 `list_containers_async` 先取得全量列表，经 `json_values` 转换后才取上限、过滤并分页。镜像等列表使用类似流程。领域常量 `MAX_CONTAINER_RESOURCE_ITEMS` 为 20,000，网络上限为 512。 | `total` 来自截取和过滤后的集合。超过上限时不能用它代表引擎总数。适配器序列化后才检查 64 MiB 限制，不能保证网络读取或解析前的内存上界。 |
| 连接与取消 | 同文件的 `connect_and` 在 `smol::unblock` 内创建 Tokio current-thread runtime，连接后协商版本。日志读取用 `tokio::select!` 观察取消标志，等待函数每 25 毫秒检查一次。 | 本地取消不等于远端已撤销写操作。运行时关闭、超时和资源回收需要分别验证。 |
| 日志分帧 | Cargo.lock 锁定 Bollard 0.21.1。该版本 `src/container.rs` 的 `LogOutput` 持有字节，`src/read.rs` 的解码器按头部长度取多路复用负载。Operlith 的 `FollowLogAssembler::append` 对每个负载调用 `String::from_utf8_lossy`，随后按流拼接文本。 | 本轮本机 Docker Desktop 上的 Docker Engine 29.10.1 使用 local 日志驱动，产生了跨负载的 UTF-8 字符。HTTP 数据块切分和 Docker 多路复用帧是不同边界。实际结果见下文，其他日志驱动和平台仍需验证。 |
| 背压和结束 | `emit_follow_log_lines` 在接收端满时等待 25 毫秒并重试。界面 `start_container_log_follow` 使用 128 条有界通道，读取和接收任务分别 detach。暂停与显示窗口各按 5,000 行和 2 MiB 限制。 | 通道限制条数，不能直接证明总字节上界。读任务完成与界面接收尾部数据的先后顺序需要测试。应用层按关键词隐藏日志行，不能保证识别所有敏感信息。 |
| 旧结果隔离 | `ContainerView::refresh` 清空资源后启动异步请求。完成时检查共享 `request_id`。 `invalidate_requests` 递增编号，并对日志和指标设置取消标志。 | 旧结果有拒绝机制。共享编号可能让不同请求互相失效。列表任务的 detach 不提供已等待退出的证据。 |
| 事件和权限 | Bollard 0.21.1 的 `src/system.rs` 提供 `events` 流，`src/container.rs` 提供生命周期接口。现有容器驱动未接入事件订阅或容器生命周期写操作。领域连接默认只读，应用层和驱动均检查镜像写操作的只读配置。 | 客户端限制不能证明服务端拒绝写操作。事件恢复、服务端授权和 Compose 需要隔离环境验收。 |
| 界面证据 | 开发计划记录 Linux x86_64 经只读测试代理连接 Docker Engine 29.9.2 的布局验收。其中提交 `82ba9c01` 修改资源名称和日志控件显示。 | 这是仓库记录的历史结果。不能作为本轮 macOS、Windows 或原生输入验收的证据。 |

## 本轮检查记录

命令输出整理为 `records/` 下的 LF 文本摘要。摘要保留退出码、数量、警告和关键输出，已移除本机路径。摘要不能视为未经处理的原始输出。环境为 macOS 27.2.1 ARM64、Rust 1.100.1。以下记录绑定上述源码基线。复现实验见[隔离环境步骤](lab/README.md)。

| 命令 | 实际结果 | 日志 |
| --- | --- | --- |
| `cargo fmt-check` | 退出码 0 | [验证摘要](records/verification.txt) |
| `cargo test --locked -p operlith-domain -p operlith-app --lib container -- --test-threads=1` | 22 项通过，退出码 0。按名称筛选测试。 | [验证摘要](records/verification.txt) |
| `cargo test --locked -p operlith-infra-container-docker -p operlith-infra-container-registry -- --test-threads=1` | 25 项通过，5 项忽略，退出码 0。忽略项需要真实 Docker 或 Registry。 | [验证摘要](records/verification.txt) |
| `cargo test --locked -p operlith-tool-container -- --test-threads=1` | 52 项通过，退出码 0。覆盖界面代码行为，无法证明实窗交互。 | [验证摘要](records/verification.txt) |
| `cargo build --locked -p operlith-bin --bin operlith` | 退出码 0。构建日志含警告，见摘要。 | [验证摘要](records/verification.txt) |
| `cargo clippy-all` | 退出码 0。存在 `block v0.1.6` 的 Rust 未来兼容性警告。构建另有 macOS 链接器压缩展开表大小警告。 | [验证摘要](records/verification.txt) |
| `cargo test-all` | 118 组汇总 3,252 项通过，0 项失败，45 项忽略，退出码 0。上表定向测试与全工作区测试有重叠，不能相加。 | [验证摘要](records/verification.txt) |
| Registry 两项 ignored 测试 | 本机回环地址 55866 和 56748 分别通过同一组 2 项测试。后一次使用 tmpfs 保存合成清单。此结果只覆盖 Registry 读取。 | [服务记录](records/services.txt) |

两次专属 Compose 服务及首次产生的匿名卷已清理。见[启动与清理摘要](records/services.txt)。本轮仍未运行 Docker 驱动原有的 3 项 ignored Engine 测试。第一项会读取全机容器清单，另两项会创建和删除容器。真实 Registry 测试和定向只读日志探针未覆盖这些路径。

## 真实引擎的日志实验

使用独立合成容器和锁定的 `DockerDriver`，由[实验说明](lab/stream-test.md)复现。测试限定完整 ID、名称和标签，驱动读取前会协商 API 版本。探针不执行容器写操作。测试容器由专属 Compose 服务触发输出。启动和清理结果见[日志实验摘要](records/stream.txt)。

- 持续读取按顺序接收 20,000 行。两次主动背压后的重试保持顺序。长行存在结束标记，但出现 3 个替换字符，长度为 16,403 字节，完整性断言失败。第二次持续背压中取消成功。探针退出码为 1，见[运行摘要](records/stream.txt)。此实验未验证界面显示、队列容量或窗口关闭。
- 历史读取的 `tail=1` 未返回完整长行。引擎帧检查发现该次只返回 14 字节的末段，前缀已缺失，单靠增量解码无法恢复。历史 `tail=4` 返回的负载长度为 10、10、16,384、14 字节。中文字符跨越最后两个负载，逐负载解码产生替换字符。CLI 回读可拼出预期长行。见[帧摘要](records/stream.txt)。这一结果限定于本次引擎、日志驱动和合成负载。
- 持续读取需要按流保留未完成的 UTF-8 字节。历史读取还需明确引擎按记录截断时的语义。应向用户标示可能缺失的行前缀，不能凭空补齐。后续测试须分别覆盖两条读取路径。
- 使用全新合成容器重跑，顺序、背压、长行失败和取消结果一致。两次专属流项目清理后，容器、网络和卷计数均为零，见[运行与清理摘要](records/stream.txt)。
- [事件摘要](records/services.txt)只有 CLI 历史观察到的 3 条停止、退出、销毁事件。该基线的程序没有接入实时事件订阅。事件记录不能证明程序的订阅、重连或恢复行为。

## 原生界面

[原生界面实测](04-native-review.md)记录 macOS ARM64 单个浅色窗口，通过只读适配器连接专属容器。列表、详情、历史日志、单次指标和手动断线恢复有实测记录。网络字段差异见[原生测试摘要](records/native.txt)。适配器的概览信息为合成数据，镜像、网络和数据卷独立列表为空。物理输入、VoiceOver、其他平台及自动重连仍未验收。

截图地址栏中的 Unix socket 路径属于本次专用测试端点。该临时地址已清理，不含个人信息或凭据，保留用于辨识测试连接。

记录中的成功仅适用于执行时的工作区和环境。C0 整体验收尚未通过。本文是供评审的设计证据，设计尚未实施，也没有修改项目代码或远端仓库。

## 后续验收

1. 使用专属测试引擎、合成资源和独立端点。确认目标后运行驱动的三个 ignored Engine 测试。现有测试使用本机默认连接。第一项读取全机容器清单，另两项创建和删除带固定前缀的容器，不能直接对日常引擎运行。
2. 在合成资源上验证列表超过上限、筛选和页间变动。记录实际总数、截断标记与内存峰值。测试事件重复、断线和队列溢出，随后比较重新获取的资源状态。
3. 在本轮已复现的长行场景上验证修复。补充慢消费者、超长行、尾部排空和任务退出测试。检查其他日志驱动和平台的行为。
4. 在隔离端点切换期间延迟旧请求，确认旧结果不能覆盖新端点。对写操作模拟响应丢失并执行只读核对，记录未知结果，禁止自动重试。
5. 用合成 Compose 项目验证配置来源、目标端点、部分失败和卷保留。分别记录各平台实窗、键盘、输入法与辅助技术结果。未执行的平台保持待验收。
