# Operlith 产品收敛与长期维护规划

本规划的进度与证据以 2026-12-30 提案原始取证为准。实施队列继续由 [主线设计与开发计划](01-development-plan.md) 的 00–37 任务表维护。O1–O4 描述战略方向，保留原编号、前置和验收条件。生产操作仍需单独授权。

## 1. 可行性、科学性与产品决策

Operlith 是本地优先的原生个人开发者工作站。用户已明确当前产品可以满足个人使用。这个判断反映使用价值，不能证明跨平台、真实服务和写入路径均已验收。保留数据库、容器、Git、SSH/SFTP、API、Kafka/MQTT、对象存储、系统监控和现有剪贴板能力。以实际需求、严重缺陷、可靠性、性能、原生可用性和长期维护成本决定投入。项目不以功能数量、通用框架或 AI 能力为目标扩展。

方案 A 保留 Rust、GPUI 和 GPUI Kit，以及现有领域、用例、驱动和静态工具边界。完成必要的在途修复与验收，按需求维护。该方案可复用现有本地工具，仍需持续维护跨平台和真实服务证据。它不会自动提供跨资源复杂查询。目前没有证据表明 Operlith 必须填补这一缺口。

方案 B 延期建设独立资源查询层或自定义 DSL、通用 SQL。它需要类型目录、执行算子、运行预算、缓存和协议入口，会增加采集、授权、进程生命周期和版本维护工作。现有事件刷新、真实数据库查询和系统监控可覆盖已知个人核心任务，新增查询层的收益尚无测量证据。传统数据库查询继续由已有驱动执行。保留 SQL 编辑、真实查询、补全和 Schema，以及容器过滤与指标。

方案 C 不选 Agent 编排、调度、多 Agent、Memory、独立 TSDB、通用 MCP Gateway、分布式控制面、Kubernetes 管理或 GUI 框架迁移。这些能力不是当前个人工作站的必需项。Personal Agent Platform（PAP）独立研究 Agent 感知、执行、证据及通用查询。Operlith 不复制其实现，也不要求安装它。两者不共享源码、进程、凭据、数据、协议、发布或验收。若出现明确使用案例，再单独评审有限的标准化只读资源接口。当前外部调用保持默认关闭。

建议两项目的研发投入约为 PAP 80%、Operlith 20%。这只是资源配置建议，不代表固定工时、历史统计或调度变更。重大缺陷、数据安全或兼容性问题可临时提高 Operlith 优先级。若固定本地操作无法满足重复、具体且可验证的工作流，先评估现有用例组合和单资源受控读接口，再评估额外复用。缺少需求证据时不新增依赖或服务。

## 2. 固定源码与进度

提案原始取证时核查的 2026-12-30 main [3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe](https://github.com/bruceblink/Operlith/commit/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe)。

- [composition.rs](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-bin/src/composition.rs#L19-L153) 和 [tool_registry.rs](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-app/src/tool_registry.rs#L17-L86) 已提供服务装配、单一存储所有者与工具登记。工具可见性/静态插件登记不等于授权。
- [PR #140](https://github.com/bruceblink/Operlith/pull/140) 已合并，日志复制/导出有固定范围与 2 MiB 输出预算。原生保存对话框、跨平台实窗待补。
- [PR #141](https://github.com/bruceblink/Operlith/pull/141) 已合并。[事件驱动](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-infra-container-docker/src/event_operations.rs#L10-L69) 只提示重新读取资源。应用层 [ContainerEventInbox](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-app/src/usecases/container_service/container_event_follow.rs#L19-L100) 为每个端点维护四类失效标记。重复和乱序事件不会增长队列。
- [PR #142](https://github.com/bruceblink/Operlith/pull/142) 已合并。[event_refresh.rs](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-tool-container/src/view/event_refresh.rs#L10-L151) 实现 250 ms 检查、30 s 周期核对、1–30 s 退避及端点隔离。相关证据见[离屏回归](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-tool-container/src/view_event_refresh_tests.rs)与[真实 Engine 测试源码](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-tool-container/src/view_event_live_tests.rs)。历史验收记录本机 Mac ARM64、Docker Engine 29.10.1、3439 项通过、52 项忽略。另一次指定真实 Engine 测试通过，本次未复跑。真实隔离连接断开恢复、完整快照重新同步、已选详情自动读回与原生交互仍待验收。任务 08 尚未完成。
- [真实 PostgreSQL 外键 JOIN 及 UI 测试](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-tool-dbclient/src/views/query_tab/join_completion_tests.rs#L264-L395) 已存在。正式 Mac 入口、MySQL 扩展、事务和取消按任务 10–14、22–23 分别验收。Linux 或离屏结果不能替代对应的原生验收。
- 2026-12-30 核查当时的 [Desktop CI 52668843987](https://github.com/bruceblink/Operlith/actions/runs/52668843987) 中，Source quality gates 已成功，Windows、Linux、macOS 作业仍在运行。该记录不代表后续 CI 已通过。正式发布版本仍为主计划所列 v0.11.0。合并提交不代表新版本。
- 测试证据见 [C1–C7 分阶段验收](testing/2026-12-29-container-workbench/01-acceptance.md)、[数据库和数据路径](testing/2026-12-29-workbench/02-domain-verification.md)及[历史工作台验收](testing/2026-12-29-workbench/01-workbench-evidence.md)。提案原始取证时未重新运行产品 Rust、Docker 或原生界面测试。该取证不新增通过记录。

## 3. 目标架构与非目标

GPUI 工作台通过应用用例调用对应领域驱动。组合根负责装配服务并持有唯一的本地存储。应用按端点管理会话和有界任务，通过结果回读更新工作台展示。

Docker 会话、SQL 事务、SSH/SFTP 和消息保留各自的语义。资源键包含端点身份、类型、原始 ID 和代次。事件只提示重新读取，异步请求须核对当前目标和代次。回读结果更新展示状态。错误保留草稿并标记旧数据。权限变更清除受保护数据。停止等待后仍须核验资源是否已回收。

生产只读、最小权限、本地敏感配置保护和单一 redb 存储所有者继续有效。结果未知时不自动重试。保留 J 系列安全实验记录与约束，未验收的生产 Worker、IPC 和 MCP 入口保持关闭。未来若批准有限接口，须单独验证调用主体、能力版本、目标、域、有效期、输出限额、撤销、审计和回读。外部调用不得执行任意 SQL 或 Shell。正常桌面操作不依赖 AI 或其他服务。

## 4. O1–O4 维护路线与分阶段验收

### O1 现有功能收口

沿主计划保留 00–07 的现有证据和未覆盖范围。任务 07 的复制与导出已有离屏和隔离文件证据，原生保存对话框及跨平台实窗仍待验收。当前优先完成任务 08 的真实隔离端点断连、退避、自动重连、全量核对、详情一致、权限切换及退出验收。使用单独测试资源和端点，不停止用户 Engine。核对实际 Engine 回读与当前端点代次一致，验证未授权写入为零、旧响应不污染新状态、任务数有界、关闭后资源确实回收。静默、重复和乱序事件也须覆盖。250 ms 检查、30 s 周期和 1–30 s 退避是当前行为。验收须测量真实恢复。09 指标按原前置核验。

10–14、22–23 补充已有工作流的真实验证、取消、事务、写入保护和正式入口证据。14 仍须按原范围验证 MySQL 外键 JOIN 扩展。15 的生产容器生命周期写入接口尚待实现。按原范围实现启动、停止、重启和删除，并核对确认、拒绝、超时及回读。删除默认保留数据卷。16 已有镜像拉取、标记、推送和删除能力。按权限与目标逐项验证预览、执行、未知结果和回读，不自动重试未知写入。

17 Compose、30 Podman 与远程多端点、31 跨工具草稿及 DB-P3–P5 的新增范围须先审查具体需求、风险和维护价值。17、30、31 是 32 的直接前置。未批准或未完成且尚未另行变更范围时，32、33、36、37 不能视为通过。34、35 可按各自前置独立验收。若缩小发布范围，须先独立审查并同步任务表、依赖图和验收条件。延期不等于通过。

### O2 稳定性与性能基线

按 18–29 的现有工具和 32–36 的汇合验收条件，优先实测启动、连接与断线、查询、日志长稳、列表滚动、标签切换、退出和回收。维持三种 UI 窗口尺寸、明暗主题、键盘、CJK IME、无障碍及平台矩阵。缺少原生证据时保留未验收状态。Mac ARM64 优先，Windows x64 和 Linux x86_64 按固定候选分别验收。

基线和候选使用相同硬件、Release 配置和数据，各运行至少五轮。记录冷暖启动、交互 P50/P95/P99、CPU、GPU、RSS、帧时间、采样和任务数。主计划建议 Mac ARM64 首轮使用 30 分钟固定负载，关闭后观察 5 分钟。发布前按风险延长。16.7 ms 帧预算和本地反馈 P95 ≤100 ms 仍是候选目标。可重复的退化按原规则暂停。数据损失、越权、错目标、崩溃和结果串用须为零。缺少证据时记录未执行事项、环境和复验方案。

### O3 稳定版本发布

目标发布范围内的 33–37 汇合验收和发布规范通过后，才评审独立发布。未批准的可选扩展仍是当前 DAG 的前置。需要缩小范围时，先独立审查并同步任务表、依赖图和验收条件，记录延期与回退。

固定完整提交、工作树、依赖和平台验收结果。按 [桌面发布规范](06-desktop-release.md)核对安装、升级、配置与主密钥保护、备份和真实恢复、卸载不删除用户数据、签名、清单及校验和。缺少对应平台、签名或安装升级证据时保留未验收状态。文档 PR 不发布、部署或变更 CI。

### O4 长期维护模式

以个人反馈、回归、依赖和安全维护为主。记录实际问题、复现步骤、受影响平台、已知与未知影响、替代方案、成本和回退。先处理数据保护和紧急缺陷，再处理兼容性、性能和原生可用性问题。功能扩展须有可证明的重复需求，复用现有领域路径，并避免增加常驻负担。每次变更按现行流程验收、提交独立 PR，保留真实安全与功能回归证据。不新建自动化任务。保持独立发布和架构。功能足够时不为下一阶段强行增加特性。

## 5. 研究限制

依据《Dolt项目评估》和《评估项目路线并提交PR》两份讨论、固定源码、仓库既有证据和核查当时的 CI 状态。产品成熟度是使用价值判断，不能证明跨平台验收通过。是否需要新查询运行时尚未做真实用户对照，本工作站不预研实现。只有实际需求和成本收益证据充分时才重新评估，优先单资源接口并保持兼容。O1–O4 和投入比例不表示已完成状态或固定工期。
