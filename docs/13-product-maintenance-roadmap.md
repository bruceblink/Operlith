# Operlith 产品收敛与长期维护规划

日期：2026-12-30。状态：设计提案，待普通审查。唯一实施队列仍为 [主线设计与开发计划](01-development-plan.md) 的 00–37 任务表；O1–O4 是战略视角，不替换编号、前置或验收，不隐式授权生产操作。

## 1. 可行性、科学性与产品决策

Operlith 是本地优先的原生个人开发者工作站。用户已经明确当前产品可以满足个人使用；成熟是产品价值判断，并非所有跨平台、真实服务和写入路径均已验收。保留数据库、容器、Git、SSH/SFTP、API、Kafka/MQTT、对象存储、系统监控和现有剪贴板能力。以真实使用需求、严重缺陷、可靠性、性能、原生可用性和长期维护成本决定投入。不以功能数量、通用框架或 AI 能力为目标扩展。

方案 A（推荐）：Rust + GPUI/GPUI Kit、既有模块化领域/用例/驱动/静态工具边界不变，完成必要的在途缺陷与验收、按需求维护。优点：复用广泛且已验证的本地工具；成本是需要跨平台和真实服务证据持续维护。缺点：不会自动获得跨资源复杂查询，但目前没有证据证明这一缺口必须由 Operlith 填补。

方案 B（延期）：独立资源查询层或自定义 DSL/通用 SQL，引入类型目录、执行算子、运行预算、缓存和协议入口，增加采集、授权、进程生命周期和版本维护面。在当前事件刷新、真实查询和系统监控可回答个人核心任务的情况下，收益未得到可测量证据；不作为 Operlith 主线。传统数据库查询仍由已有驱动执行；不得删减 SQL 编辑、真实 SQL、补全和 Schema、容器过滤与指标。

方案 C（不选）：Agent 编排、调度、多 Agent、Memory、独立 TSDB、通用 MCP Gateway、分布式控制面、Kubernetes 管理或新的 GUI 框架迁移。这些能力不属于现有个人工作站必需项。Personal Agent Platform（PAP）承担 Agent 感知/执行/证据及通用查询的独立研究，Operlith 不从其复制实现，也不要求安装它。不引入对 PAP 的源码、进程、凭据、数据、协议、发布或验收依赖。未来若有明确使用案例，单独评审有限标准化只读资源接口；当前外部调用保持默认关闭。

建议相对两项目研发投入 PAP 80%、Operlith 20%，仅为资源配置建议，并非固定工时、历史统计或调度变更，重大缺陷、数据安全或兼容性可临时提升 Operlith 优先级。真实需求可推翻假设：若固定本地操作不能满足重复、具体、可验证的工作流，则先评估现有用例组合、单资源受控读接口，再评估额外复用；没有需求证据不新增依赖或服务。

## 2. 固定源码与进度

2026-12-30 核查 main [3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe](https://github.com/bruceblink/Operlith/commit/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe)。

- [composition.rs](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-bin/src/composition.rs#L19-L153) 和 [tool_registry.rs](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-app/src/tool_registry.rs#L17-L86) 已提供服务装配、单一存储所有者与工具登记。工具可见性/静态插件登记不等于授权。
- [PR #140](https://github.com/bruceblink/Operlith/pull/140) 已合并，日志复制/导出有固定范围与 2 MiB 输出预算。原生保存对话框、跨平台实窗待补。
- [PR #141](https://github.com/bruceblink/Operlith/pull/141) 已合并。[事件驱动](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-infra-container-docker/src/event_operations.rs#L10-L69) 不把事件作为权威状态，应用层 [ContainerEventInbox](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-app/src/usecases/container_service/container_event_follow.rs#L19-L100) 四类失效位集合、每端点独立，重复/乱序不会增长队列。
- [PR #142](https://github.com/bruceblink/Operlith/pull/142) 已合并。 [event_refresh.rs](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-tool-container/src/view/event_refresh.rs#L10-L151) 的 250ms 检查、30s 周期核对、1–30s 退避及端点隔离，结合 [离屏回归](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-tool-container/src/view_event_refresh_tests.rs) 与 [真实 Engine 测试源码](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-tool-container/src/view_event_live_tests.rs)。历史验收记录本机 Mac ARM64、Docker Engine 29.10.1、3439 项通过、52 项忽略，另一次指定真实 Engine 测试通过（非本次复跑）；真实隔离连接断开恢复、完整快照重新同步、已选详情自动读回与原生交互仍开放，任务 08 未关闭。
- [真实 PostgreSQL 外键 JOIN 及 UI 测试](https://github.com/bruceblink/Operlith/blob/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe/crates/operlith-tool-dbclient/src/views/query_tab/join_completion_tests.rs#L266-L396) 已存在；正式 Mac 入口、MySQL 扩展、事务/取消等按任务 10–14、22–23 分别验收，不以 Linux 或离屏结果替代。
- 本次核查 [Desktop CI 52668843987](https://github.com/bruceblink/Operlith/actions/runs/52668843987) 在运行；Source quality gates 成功，Windows、Linux、macOS 作业尚未完成。最新正式版本仍为主计划所列 v0.11.0；合并提交不代表新版本。
- 当前测试证据见 [C1–C7 分阶段验收](testing/2026-12-29-container-workbench/01-acceptance.md)、[数据库/数据路径](testing/2026-12-29-workbench/02-domain-verification.md) 和 [历史工作台验收](testing/2026-12-29-workbench/01-workbench-evidence.md)。未重新运行产品 Rust、Docker 或原生界面测试；本文件不新增通过记录。

## 3. 目标架构与非目标

```text
GPUI native tools -> existing app use cases -> per-domain drivers
                                    -> single local storage owner
                                    -> per-endpoint session / bounded tasks
                                    -> readback + visible outcome
```

保留领域差异，避免通过通用数据表抽象抹去 Docker 会话、SQL 事务、SSH/SFTP 和消息语义。资源键绑定端点身份、类型、原始 ID 和代次；事件触发失效，不作为事实；异步请求按当前目标与代次核验。读回才改变权威展示状态，错误保留草稿、标记旧数据；权限变更清除受保护数据，取消等待不等于资源已回收。生产只读、最小权限、敏感配置本地保护、单一 redb owner 与未知结果不自动重试不变。保留 J 系列的安全实验记录与约束，未验收生产 Worker/IPC/MCP 接入保持关闭；不因产品收敛删除现有代码，也不扩大能力。若未来有限接口被批准，调用主体、能力版本、目标、域、有效期、输出限额、撤销、审计及回读单独验证；不接受任意 SQL/Shell 外部调用，不将正常桌面路径依赖 AI 或任何服务。

## 4. O1–O4 维护路线与分阶段验收

### O1：现有功能收口

沿主计划保留 00–07 的现有证据与未覆盖范围。优先关闭任务 08 的真实隔离端点断连、退避、自动重连、全量核对、详情一致、权限切换及退出；使用单独测试资源/端点，不停止用户 Engine。验证实际 Engine 回读和当前端点代次一致、未授权写入零、静默/重复/乱序及旧响应不污染、有限任务数、关闭后资源实际回收。保留 250 ms 检查与 30s 周期、1–30s 退避作为当前行为，测量真实恢复而不是等定时触发就判通过。09 指标按原依赖核验。10–14、22–23 只补已存在工作流的真实性、取消/事务/写入保护与正式入口证据，不重复完成项。15/16 的现有生命周期写入先补回读与未知结果，不盲目扩展；17 Compose、30 Podman/远程多端点、31 跨工具草稿及 DB-P3–P5 等新增范围必须有具体个人需求、风险和维护价值审查后才排期。主计划原节点和前置不删不变；未通过范围继续开放，若减范围须独立评审更新任务图/验收，不能假装通过。

### O2：稳定性与性能基线

按 18–29 现有工具与 32–36 汇合门禁，优先实测日常调用：启动、连接/断线、查询、日志长稳、列表滚动、标签切换、实际退出与回收。维持原 UI 三窗口尺寸、明暗、键盘、CJK IME、无障碍及平台矩阵；无原生证据不能替代。Mac ARM64 优先，其余 Windows x64/Linux x86_64 按冻结候选独立验收。复用主计划五轮相同硬件/Release/数据，冷/热 P50/P95/P99、CPU/GPU/RSS、帧时间、采样与任务计数；固定 30 分钟负载和关闭后 5 分钟观测，并在发布前按风险延长。现行 16.7ms 帧预算、P95 ≤100ms 为候选而非已实测达标；可重复的退化按原规则暂停。重大数据损失、越权、错目标、崩溃和结果串用零容忍。若负载受限导致缺证据，明确记录未执行、环境和复验方案，不更改标准。

### O3：稳定版本发布

仅在目标发布范围的原 33–37 汇合与发布规范通过后评审独立发布；不能让未批准的可选扩展隐式阻塞发布，也不能跳过仍属于目标范围的门禁。范围收缩先走独立变更（任务表/图保持一致），记录延期及回退。固定完整提交、工作树、依赖及各平台验收；安装、升级、配置/主密钥保护、备份与真实恢复、卸载不删用户数据、签名、清单和校验和，遵循 [桌面发布规范](06-desktop-release.md)。无实际对应平台、签名、安装/升级证据保持未验收。文档 PR 不发布、部署或变更 CI。

### O4：长期维护模式

以个人实际反馈、回归、依赖与安全维护为主。记录实际问题、可复现步骤、受影响平台、已知和未知影响、可行替代、成本与回退。优先数据保护/紧急缺陷，再兼容、性能、原生可用性；功能扩展须有可证明的重复需求，复用现有领域路径且不引入常驻负担。每次按现行工程验收、独立 PR、真实安全/功能回归和证据，不新建自动化任务。保留独立发布与架构，功能足够时不强行为下一阶段寻找新特性。

## 5. 研究限制

依据已实际读取的《Dolt项目评估》共享讨论、固定源码、仓库既有证据及当前 CI 状态。产品成熟度为使用价值判断，非跨平台验收证明。新查询运行时是否需要的反事实尚未做真实用户对照；不在本工作站预研实现。只有实际需求和成本收益证据充分才重新评估，优先单资源接口、保持兼容。O1–O4 与分配比例不是已完成状态或固定工期。
