# Operlith 产品设计

更新：2026-12-26。产品定位、品牌与原生技术路线已确定。本文维护产品设计和验收原则，任务顺序与状态只在[主线开发计划](01-development-plan.md)维护。

## 产品定位与技术路线

Operlith 面向需要在本机诊断、连接、查询、编辑和交付软件的开发者与系统工程师。人类可以独立使用工作站。获授权的 AI 客户端可逐项使用已验收的版本化能力。PAP 不构成依赖，外部调用与数据出站默认关闭。

Operlith 是桌面软件。主窗口可调整尺寸，弹窗在最小主窗口内验收。具体要求见[UI 验收标准](04-ui-acceptance-standard.md#6-响应式验收矩阵)。

现有原生界面是后续开发基线。按实际工具的功能、数据保护和安全要求逐项改进。保留用户数据与回退路径，不自动执行数据迁移。工作流不扩展为完整 IDE 或通用 Agent 调度平台。

桌面使用 GPUI Kit 和 GPUI。当前 `Cargo.lock` 锁定 `gpui-kit 1.0.0` 和 `gpui 0.3.0`。后续功能在现有正式入口和工具视图中迭代，复用现有领域接口。

## 品牌与应用身份

产品名为 Operlith。Facet 标志由两个互补切面围合成 O，表达人类与 AI 使用共享的本地工作空间。标志使用石墨青、翡翠青和温白。软件图标源为 [SVG](../scripts/icons/operlith.svg)，另有[浅色](../scripts/icons/operlith-mark-light.svg)和[深色](../scripts/icons/operlith-mark-dark.svg)标志。

共享原生桌面左上角的 Facet 品牌图标和槽位均为 `32x32`，明暗主题使用已有标志变体。

应用标识为 `app.likanug.operlith`。数据目录使用 `ProjectDirs::from("app", "likanug", "operlith")`，凭据使用独立的 Operlith 名称。旧版本和用户数据保持原状。

## 原生界面与工具工作流

正式入口显示中文工具总览，支持工具搜索、分类和网格或列表视图。左侧导航显示已启用的工具，支持管理工具的显示位置和顺序。设置入口位于左下角。各工具在中央工作区显示原有中文页面和标签。系统监控保留概览、CPU、内存、GPU、磁盘、网络、功耗、温度和进程页，按平台支持情况显示数据。

主窗口沿用原生可调整尺寸。常规逻辑下限为 `1008x672`，默认宽度为 1200 逻辑像素，高度按现有比例计算。布局须在最小窗口内保持主要操作可达。桌面产品无需移动端布局。

- 数据库保留连接、对象导航、查询标签、结果和事务语义。
- Git 保留仓库、分支、文件、差异、暂存与撤回操作。
- SSH/SFTP 保留主机、终端、文件与传输状态。
- API、Kafka、MQTT、容器和对象存储保留各自资源和操作语义。
- 剪贴板按平台和用户启用状态提供本地历史。

[PR #127 单文件原型](prototypes/operlith-v0.5/Operlith-V0.5-Interactive.html)与独立工作台预览保留为历史设计资料。正式窗口和真实业务的历史证据见[Mac ARM64 实窗复验](11-v0-tool-inventory.md#mac-arm64-实窗复验)。后续任务由[主线开发计划](01-development-plan.md)维护。

## 跨工具交互规则

- 始终标明资源归属、当前工作空间、连接与环境、活跃标签、状态和主要操作。统一导航与快捷键，保留工具的领域差异。
- 选择、筛选、排序、刷新和异步切换保持对象身份与代次。迟到结果不得覆盖当前上下文。保留草稿、滚动锚点和选择，必要时提示变更影响。
- 区分空、加载、进度、成功、失败、取消、不支持、缺失和过期。任务实际停止并回收资源后才报告取消成功。失败后允许有界重试。
- 键盘可到达，焦点可见且可归还。验收输入法、辅助技术、明暗主题、字体缩放、长内容、小窗口、可访问名称和非拖动操作。状态不能仅靠颜色或动画表达。
- 危险操作显示对象、影响、预览、确认和执行后回读。人类与 AI 共用领域能力，各自接受授权。外部访问默认关闭，凭据按需使用，遵守[本地能力安全规范](09-local-capability-security.md)。
- 最近使用与收藏分别记录。修改工作区时保留已验证的安全语义、用户数据与回退路径。

## 性能设计原则及比较办法

复用 Operlith 已有的[结果分页](../crates/operlith-ui/src/result_paging.rs)、[结果内存预算](../crates/operlith-ui/src/result_memory.rs)与[性能采集](../crates/operlith-ui/src/profiling.rs)机制。历史结果不代表当前改动已达目标。原始源码见[固定提交](https://github.com/bruceblink/operlith/tree/86fb093a42e90f0007427d5018bbe91155a30cd3)。

固定相同合成数据、操作脚本、Release 构建、机器、系统、刷新率、DPI 和采样窗口，至少测五次。以同机器现有原生版本为基线比较冷启动、热启动、P50/P95/P99、峰值 RSS、CPU/GPU、实际帧呈现和资源回收。不能测量的项目明确记录缺口。

- **负载 A，Git 或文件对象**：覆盖 1k、10k、100k 项。进入目录、刷新和切换筛选，检查可见行数、选中对象稳定性和旧代次隔离。测首屏、输入到可见反馈、内存和取消时间。
- **负载 B，系统进程**：覆盖 1k、10k 合成进程。固定采样频率，执行滚动、排序和搜索。检查索引稳定性、隐藏窗口绘制、采样新鲜度和漏帧。AI 并发读取不得额外触发全量采样或阻塞界面。
- **负载 C，数据库结果**：使用本地合成 SQLite 或获授权的测试 PostgreSQL，覆盖 10k、100k 行、宽表、长文本和慢查询。检查分页、内存上限、取消与连接回收。未经授权的写入、超量输出和越权字段必须拒绝。

持续滚动以 60Hz、16.7ms 为目标帧预算。常规本地选择和键盘反馈的目标为 P95 ≤100ms。这些是候选目标，实测结果需单独记录。输入到可见反馈的物理时延需要合成器记录或同步高帧率录像。输入法组合与提交、VoiceOver、键盘焦点和真实窗口行为分别验收。渲染提交时间不能证明物理时延。

## 固定源码参考

以下源码用于研究实现机制。三个项目均未在本次文档核对中运行程序、基准或原生窗口，因此不据此比较产品速度。借鉴行为和测量方法，不复制 AGPL 源码、图标或视觉资产。再次使用 MIT 内容前核查具体文件许可证并保留通知。Operlith 继续使用 GPL-3.0-only。

### Arke：大型目录与快速反馈

- `Koimsurai/Arke@87fbe97142b66ca3a69a6c699007eae14edc454b`，Cargo 声明 AGPL-3.0-only。
- [列表实际源码](https://github.com/Koimsurai/Arke/blob/87fbe97142b66ca3a69a6c699007eae14edc454b/crates/app/src/explorer/view/list.rs#L1178-L1222)：文件和网格使用 GPUI uniform_list，按可见行范围构造；保持滚动句柄。并非全量绘制。
- [排序实际源码](https://github.com/Koimsurai/Arke/blob/87fbe97142b66ca3a69a6c699007eae14edc454b/crates/app/src/explorer/sort_filter.rs#L220-L280)：后台排序带 generation/version 与当前排序条件校验；旧结果不覆盖新列表；文件夹大小递增时避免每条结果重排。
- [测量入口](https://github.com/Koimsurai/Arke/blob/87fbe97142b66ca3a69a6c699007eae14edc454b/crates/app/src/bench.rs) 和 [列表测量](https://github.com/Koimsurai/Arke/blob/87fbe97142b66ca3a69a6c699007eae14edc454b/crates/app/src/bench_list.rs)：提供测量代码；README 数字不作为 Operlith 实测。
- **设计建议：** Git/SFTP/对象存储对象导航共用清晰的面包屑、筛选、键盘、分栏与选择稳定性；后台工作有界，行级渐进更新，目录节点取消与代次隔离。不是为 Operlith 增造完整 Windows 文件管理器。

### Argus：实时诊断与 AI 读取

- `Ray-lea/Argus@d0b2cde1e01593b53fc82116d837f223a056379c`，Cargo 声明 AGPL-3.0-or-later。
- [视图模型](https://github.com/Ray-lea/Argus/blob/d0b2cde1e01593b53fc82116d837f223a056379c/crates/argus-view-logic/src/model/process_rows.rs#L40-L70)：以 Arc<Snapshot> 和索引组织进程行，避免每次 UI 更新全量克隆源数据。
- [表格实际渲染](https://github.com/Ray-lea/Argus/blob/d0b2cde1e01593b53fc82116d837f223a056379c/src-gpui/src/frontend/tables/body.rs#L19-L95)：可见范围构造、共享滚动；辅助技术启用时回到组件行。优化不应以牺牲无障碍为代价。
- [AI 入口](https://github.com/Ray-lea/Argus/blob/d0b2cde1e01593b53fc82116d837f223a056379c/crates/argus-app/src/automation.rs) 和 [协议校验](https://github.com/Ray-lea/Argus/blob/d0b2cde1e01593b53fc82116d837f223a056379c/crates/argus-app/src/automation/protocol.rs#L100-L170)：MCP stdio bridge 通过本地管道读取宿主已采样的数据；独立版本、查询约束和字段最小化，而非任意进程命令。
- **设计建议：** 系统监控以总览→趋势→进程/容器/网络明细→诊断结论为单一工作流；采样与 UI 呈现解耦；AI 读取相同有界采样，声明采样时刻、缺失和平台能力。关闭可选接入仍可正常使用 GUI。

### Tabletist：结构化数据库工作流

- `igor-alexandrov/tabletist@635505df1fa5bae7d0438f07386958f7bfcca84d`，Cargo 和 LICENSE 声明 MIT；实际 UI 使用 egui，不误称 GPUI。
- [网格源码](https://github.com/igor-alexandrov/tabletist/blob/635505df1fa5bae7d0438f07386958f7bfcca84d/src/ui/grid.rs#L1190-L1215) 与 [可见行及回收测试](https://github.com/igor-alexandrov/tabletist/blob/635505df1fa5bae7d0438f07386958f7bfcca84d/src/ui/grid.rs#L3601-L3645)：可见单元格检查、可见行构建数量与遗忘网格状态回收测试。
- [查询接入](https://github.com/igor-alexandrov/tabletist/blob/635505df1fa5bae7d0438f07386958f7bfcca84d/crates/tabletist-access/src/operations.rs#L1050-L1098)：先校验请求、应用限额和 read-only 解析，检查来源并有界返回；不能保障隐藏规则的引擎拒绝。
- [AI gateway](https://github.com/igor-alexandrov/tabletist/blob/635505df1fa5bae7d0438f07386958f7bfcca84d/crates/tabletist-core/src/backend/agents.rs)：独立数据库只读会话与 GUI 会话；连接钥匙由本地 keyring 取得；提案与人工批准关联。独立会话不是跳过数据库实际最小权限的理由。
- **设计建议：** 统一连接浏览、对象详情、SQL 编辑/取消、表格、数据写入预览、导出和任务状态；AI 查询与 GUI 采用共享语义但独立配额/会话，写入只先生成明确目标、差异和审批请求。

## 工程与回退边界

在现有工具内分批修改。使用隔离数据验证真实驱动、权限、持久化与故障恢复。按[UI 验收标准](04-ui-acceptance-standard.md)核对实际平台与窗口证据，保留用户数据和回退路径。AI 能力通过独立授权与真实执行回收验收后才可开放。设计、合成测试、原生窗口、真实业务端到端与发布分别记录状态。
