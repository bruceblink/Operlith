# Operlith 产品设计

更新：2026-12-27。产品定位、品牌与原生技术路线已确定。本文维护产品设计和验收原则，任务顺序与状态只在[主线开发计划](01-development-plan.md)维护。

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

## 统一设计语言

现有实现已提供[主题令牌](../crates/operlith-ui/src/theme.rs)、[工作区尺寸](../crates/operlith-ui/src/workbench.rs)和[共享标题、工具栏与面板](../crates/operlith-ui/src/workbench_components.rs)。各工具的布局和反馈仍需逐页核对。以下规则是后续切片的设计目标，完成情况按[验收标准](04-ui-acceptance-standard.md)记录。

- **层级。** 最左工具栏负责工具切换，设置固定在左下。工具内的对象导航器可调整宽度或收起。工作区顶栏显示当前位置和主题入口。工具内部依次显示资源上下文、标签或标题、主要操作、内容和状态。常用动作靠近对应资源。低频操作放在带名称的菜单内，悬停可提供说明，键盘也能打开。
- **尺寸与密度。** 复用现有工作区尺寸。工具栏最小高 32、标签栏高 30、密集行和状态栏高 26 逻辑像素。共享工具栏允许换行，操作间距为 8，标题区间距为 12。共享面板标题使用 `text_sm` 半粗体，辅助说明使用 `text_xs` 和弱化文字。鼠标命中区域和焦点范围须按实际窗口验证。
- **颜色。** 明暗主题使用同一组语义令牌。选中行和标签使用选中背景，键盘焦点使用独立焦点环。成功、警告、失败和信息使用对应状态色，并配文字或图标。危险动作使用危险色，确认前显示资源及影响。图表颜色用于区分序列，状态色用于表达状态。减少重复面板、边框和装饰色，优先用间距与文字层级区分内容。
- **操作与状态。** 每个上下文突出一个主要动作。次要动作使用普通按钮或菜单。提交、删除、终止进程和覆盖文件前说明目标与影响。加载、空结果、过期、失败、取消和不支持分别显示原因或下一步。后台任务在当前页面显示进度，失败保留输入。停止等待时提示“查询可能仍在后台执行”。过期读数显示“数据已过期”与上次采样时间。
- **表格与趋势。** 表格固定表头，标明单位、排序方向和选择状态，允许双轴滚动。大列表按可见范围绘制，保留对象身份。趋势图显示时间范围、单位、量程和采样时刻。缺失样本留空并提示，避免用零代替。局部热度辅以数值，详细信息按需展开。
- **键盘与窄窗口。** 焦点清晰可见，关闭菜单或弹窗后返回原控件。支持输入法、可访问名称和读屏顺序。窗口收窄时先收起次要区域或换行，保留主要操作与状态；需要时通过已有导航入口打开侧栏。以现有原生窗口尺寸验收，不增加移动端布局或固定画布。

## 关键任务的交互

**系统诊断。** 用户从概览查看 CPU 趋势和高占用进程。选中一行后，通过一次激活动作进入进程页，保留 PID 与启动时间，显示采样时间和进程详情。返回一次即可恢复概览和选择。进程退出或 PID 被复用时清除旧选择并说明原因。数据过期时保留时间标记，恢复采样后更新。

**Git 与 SFTP。** 用户在当前仓库或远端目录内查找路径，面包屑可返回上级。筛选和刷新保留仍存在的选择。Git 展示差异后暂存或撤回，SFTP 写入前展示目标和覆盖影响。断线时保留草稿和已知传输结果，重连后重新检查权限。写入结果未知时先读取远端内容，再由用户决定是否重试。Git 操作后读取索引核对结果。无法确认时明确提示。

**数据库。** 用户选择连接和对象后打开查询标签。运行、停止等待、结果分页和事务状态与当前连接对应。切换标签或连接后，旧请求不得覆盖新结果。驱动无法取消时说明后台执行状态。写入须预览影响并按驱动能力确认和回读。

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

以下核对固定提交的源码与项目提供的界面图。界面图展示设计示例，未在本次核对中运行外部程序或基准，不能据此比较产品速度。借鉴交互与测量方法，不复制源码、图标或视觉资产。使用 MIT 内容前需核查具体文件许可证并保留通知。Operlith 继续使用 GPL-3.0-only。

### Arke：大型目录与快速反馈

- 固定版本 `Koimsurai/Arke@cbfdc017cd677908ac17f17ef2affb103f664a15`。Cargo 声明 AGPL-3.0-only。[项目说明](https://github.com/Koimsurai/Arke/blob/cbfdc017cd677908ac17f17ef2affb103f664a15/README.zh-CN.md)主要面向 Windows，另有 Linux 预览版。
- [界面图](https://github.com/Koimsurai/Arke/blob/cbfdc017cd677908ac17f17ef2affb103f664a15/.github/assets/hero.webp)展示路径栏、列表、选中文件预览、底部状态和带快捷键的右键菜单。
- [路径搜索](https://github.com/Koimsurai/Arke/blob/cbfdc017cd677908ac17f17ef2affb103f664a15/crates/app/src/explorer/view/context_bar.rs#L50-L104)标明搜索范围。 [列表源码](https://github.com/Koimsurai/Arke/blob/cbfdc017cd677908ac17f17ef2affb103f664a15/crates/app/src/explorer/view/list.rs#L1178-L1222)使用 GPUI uniform_list。[排序源码](https://github.com/Koimsurai/Arke/blob/cbfdc017cd677908ac17f17ef2affb103f664a15/crates/app/src/explorer/sort_filter.rs#L190-L275)检查代次和排序条件，避免迟到结果覆盖当前列表。
- [撤销从回收站还原](https://github.com/Koimsurai/Arke/blob/cbfdc017cd677908ac17f17ef2affb103f664a15/crates/app/src/explorer/restore_undo.rs#L27-L80)先检查目标。发生替换或合并而无法识别项目时，停止撤销并说明原因。Git、SFTP 和对象存储可借鉴路径范围、预览、结果与恢复提示。保留各工具的写入语义，预览按需打开。

### Argus：实时诊断与 AI 读取

- 固定版本 `Ray-lea/Argus@9d6378386e4282b36121cfcd450278d940eea484`。Cargo 声明 AGPL-3.0-or-later。项目提供 Windows 进程与性能诊断。
- [界面图](https://github.com/Ray-lea/Argus/blob/9d6378386e4282b36121cfcd450278d940eea484/docs/images/screenshot-light.png)展示性能趋势、分组进程表和局部热度。借鉴单位、量程和按需详情。Operlith 保留左下设置和原有导航，不搬移为顶部导航。
- [进程视图模型](https://github.com/Ray-lea/Argus/blob/9d6378386e4282b36121cfcd450278d940eea484/crates/argus-view-logic/src/model/process_rows.rs#L41-L70)用共享快照和索引组织行。[表格渲染](https://github.com/Ray-lea/Argus/blob/9d6378386e4282b36121cfcd450278d940eea484/src-gpui/src/frontend/tables/body.rs#L30-L98)使用可见范围和共享滚动句柄。进程页自行提供无障碍行和单元格，其他表格在启用辅助技术时使用组件行。
- [曲线设计](https://github.com/Ray-lea/Argus/blob/9d6378386e4282b36121cfcd450278d940eea484/docs/design/charts.md)按采样时间显示缺失和恢复。[性能场景](https://github.com/Ray-lea/Argus/blob/9d6378386e4282b36121cfcd450278d940eea484/docs/development/performance/scenarios.md)比较局部更新与完整重绘，并检查隐藏恢复。Operlith 采用相应检查原则，具体证据见[验收标准](04-ui-acceptance-standard.md)。
- [AI 入口](https://github.com/Ray-lea/Argus/blob/9d6378386e4282b36121cfcd450278d940eea484/crates/argus-app/src/automation.rs)和[协议校验](https://github.com/Ray-lea/Argus/blob/9d6378386e4282b36121cfcd450278d940eea484/crates/argus-app/src/automation/protocol.rs#L21-L86)提供版本化查询和限额。Operlith 的 AI 接入仍按本地授权和能力验收开放。
- 系统监控优先连通概览、趋势和进程详情，保留返回位置。采样与界面呈现分离，说明采样时间、缺失和平台能力。保留现有图表布局，按需展开详情。

### Tabletist：结构化数据库工作流

- `igor-alexandrov/tabletist@635505df1fa5bae7d0438f07386958f7bfcca84d`，Cargo 和 LICENSE 声明 MIT；实际 UI 使用 egui，不误称 GPUI。
- [网格源码](https://github.com/igor-alexandrov/tabletist/blob/635505df1fa5bae7d0438f07386958f7bfcca84d/src/ui/grid.rs#L1190-L1215) 与 [可见行及回收测试](https://github.com/igor-alexandrov/tabletist/blob/635505df1fa5bae7d0438f07386958f7bfcca84d/src/ui/grid.rs#L3601-L3645)：可见单元格检查、可见行构建数量与遗忘网格状态回收测试。
- [查询接入](https://github.com/igor-alexandrov/tabletist/blob/635505df1fa5bae7d0438f07386958f7bfcca84d/crates/tabletist-access/src/operations.rs#L1050-L1098)：先校验请求、应用限额和 read-only 解析，检查来源并有界返回；不能保障隐藏规则的引擎拒绝。
- [AI gateway](https://github.com/igor-alexandrov/tabletist/blob/635505df1fa5bae7d0438f07386958f7bfcca84d/crates/tabletist-core/src/backend/agents.rs)：独立数据库只读会话与 GUI 会话；连接钥匙由本地 keyring 取得；提案与人工批准关联。独立会话不是跳过数据库实际最小权限的理由。
- **设计建议：** 统一连接浏览、对象详情、SQL 编辑/取消、表格、数据写入预览、导出和任务状态；AI 查询与 GUI 采用共享语义但独立配额/会话，写入只先生成明确目标、差异和审批请求。

## 工程与回退边界

在现有工具内分批修改。使用隔离数据验证真实驱动、权限、持久化与故障恢复。按[UI 验收标准](04-ui-acceptance-standard.md)核对实际平台与窗口证据，保留用户数据和回退路径。AI 能力通过独立授权与真实执行回收验收后才可开放。设计、合成测试、原生窗口、真实业务端到端与发布分别记录状态。
