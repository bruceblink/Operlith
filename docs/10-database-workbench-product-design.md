# Operlith 数据库工作台产品设计与验收范围

2026 年 12 月 28 日的 SQLly 对照研究及数据库工作台设计。源码基线和许可范围见下文。当前进度见[主线计划](01-development-plan.md#当前进度)，开发顺序见[开发顺序](01-development-plan.md#开发顺序)，数据库范围见[数据库工作区](01-development-plan.md#数据库工作区)。历史验收见[工作台历史证据](testing/2026-12-29-workbench/01-workbench-evidence.md#p4)。

## 一、结论

Operlith 值得继续做数据库模块，但不应该再把它定位成一个工具集合里的“轻量 SQL 客户端”，也不应该试图复制 SQLly 全部功能。更合适的定位是：

**面向开发者与 AI 的本地优先数据库工作台：将探索数据、编写查询、分析性能、审查修改与安全执行统一在持久工作区中。**

保持 Operlith 外层开发者工作站、GPUI Kit 和官方 GPUI。数据库模块复用独立驱动、连接服务、编辑器、结果网格和现有资源预算。先提升 PostgreSQL、MySQL、SQLite 三种关系型数据库的体验深度，Redis、MongoDB 使用各自的键、集合与文档模型。不要为凑 SQLly 的引擎数量而增加驱动。未来能力由真实需求、可验证的驱动和维护成本决定。

SQLly 的主要参考价值在于把数据库客户端设计成围绕“查询前、查询中、查询后”连续工作的产品，而不在于模块数量。

## 二、实际基线与许可边界

- Operlith 研究基线：[`9819bc14ca295d474d16edddae54b585d5fec088`](https://github.com/bruceblink/Operlith/commit/9819bc14ca295d474d16edddae54b585d5fec088)，树 `6ecf09d10593fce8b23dc19207286ac30c9f8133`。
- SQLly 默认分支：[`4537769a4deafcaf025262238a455e53160a5750`](https://github.com/sql-ly/sqlly/commit/4537769a4deafcaf025262238a455e53160a5750)，树 `51549d93349e7ab102742a70be647b7356b9695b`。
- 研究时两个 Git 工作区均干净。Operlith 当时使用 Rust 和 GPUI Kit。研究基线支持 PostgreSQL、MySQL、SQLite、Redis、MongoDB。详见[基线 README](https://github.com/bruceblink/Operlith/blob/9819bc14ca295d474d16edddae54b585d5fec088/README.md)。
- SQLly 是 Rust/GPUI 的公开源码项目，但其 [README](https://github.com/sql-ly/sqlly/blob/4537769a4deafcaf025262238a455e53160a5750/README.md) 明确为 source-available，并非 OSI 意义的开源；采用 PolyForm Small Business License 及附加许可、商业许可。公开源码也不包括全部云服务和私有产品。Operlith 根许可证为 GPLv3。设计应独立实现，不复制 SQLly 源码、品牌、素材或未验证许可证兼容性的组件。
- 研究依据为源码及官方产品资料。研究时未运行 Rust 构建、连接数据库或比较两套应用的原生窗口。历史验收见主线记录，不能作为本次对照研究的实测结果。

## 三、已经拥有的资产：不从零开发

### 1. 查询工作区与稳定状态

Operlith 已有 `ConnectionSession`、`QueryPanel`、`QueryTab`、`ResultPanel`。同连接共享 Schema 缓存，各标签保存自己的连接、编辑器、数据结果和计划结果。查询、计划与统计的代次分别管理；草稿持久化有防抖代次和串行写入。结果包括 Empty、Running、Error、Invalidated、Released 和 Ok。应强化这些边界，而不是换框架。

源码：[ConnectionSession](https://github.com/bruceblink/Operlith/blob/9819bc14ca295d474d16edddae54b585d5fec088/crates/operlith-tool-dbclient/src/views/connection_session.rs#L31-L80)、[QueryPanel](https://github.com/bruceblink/Operlith/blob/9819bc14ca295d474d16edddae54b585d5fec088/crates/operlith-tool-dbclient/src/views/query_panel.rs#L60-L88)、[QueryTab](https://github.com/bruceblink/Operlith/blob/9819bc14ca295d474d16edddae54b585d5fec088/crates/operlith-tool-dbclient/src/views/query_tab/mod.rs#L42-L103)、[ResultState](https://github.com/bruceblink/Operlith/blob/9819bc14ca295d474d16edddae54b585d5fec088/crates/operlith-tool-dbclient/src/views/result_panel/mod.rs#L58-L89)。

SQLly 公开展示按标签保存连接、选择当前语句执行、跨标签恢复和查询历史。借鉴重点：用统一、可见的连接身份、执行状态、草稿恢复和历史操作，减少用户必须记忆的上下文。

### 2. SQL 智能编辑

Operlith 已有 SQL 补全、关键字、SchemaCache、别名抽取与对象定位模块。PostgreSQL 外键 JOIN 建议的范围与验收要求见[数据库专项范围](01-development-plan.md#数据库专项范围)。SQLly 在 [IntelliSense](https://sqlly.app/docs/features/query/intellisense) 和其 [completion 源码](https://github.com/sql-ly/sqlly/blob/4537769a4deafcaf025262238a455e53160a5750/client/crates/sqlly-intel/src/intellisense/complete.rs) 中展示更完整的语句作用域与真实 Schema 模型。

PostgreSQL 外键 JOIN 建议已在 Linux 隔离环境核对单列、复合键、多关系和上下文切换。Mac ARM64 正式入口验收仍待补充。MySQL JOIN 扩展单独验证驱动元数据与方言。后续可评估 CTE、子查询作用域、方言诊断和 DDL 跳转。补全须支持不完整 SQL，异步元数据绑定连接、Schema 和文档版本。外键关系不明确时展示候选或不建议，普通补全不能被权限故障阻塞。初期不采集真实列值或向 AI 发送查询结果。

### 3. 结果与编辑

Operlith 已有虚拟化网格、分页、双轴滚动、选择、单元格修改确认、行删除、结果比较和数据导出。底层 [QueryResult](https://github.com/bruceblink/Operlith/blob/9819bc14ca295d474d16edddae54b585d5fec088/crates/operlith-domain/src/entities/query.rs#L95-L155) 保存列名、类型、行、耗时、影响行数、警告、截断标记，并计算保留字节。它还没有把每个结果列的来源表/列作为公共字段表达；因此不应仅凭列名推断任意查询可编辑。保留现有单表、可靠定位键和只读写入口校验。

SQLly 的 [Row Editor](https://sqlly.app/docs/features/results/row-editor) 将结果行映射到真实表结构，以类型、空值、约束、外键供表单使用。其 [结果视图](https://sqlly.app/features) 可将同一次查询结果切换为网格、透视与图表。对应源码有独立[行编辑器](https://github.com/sql-ly/sqlly/blob/4537769a4deafcaf025262238a455e53160a5750/client/apps/gpui/src/row_editor.rs)、[透视](https://github.com/sql-ly/sqlly/blob/4537769a4deafcaf025262238a455e53160a5750/client/apps/gpui/src/result_pivot.rs)与[图表](https://github.com/sql-ly/sqlly/blob/4537769a4deafcaf025262238a455e53160a5750/client/apps/gpui/src/result_chart.rs)模型。

复用已有查询结果快照，按需补充执行 ID、连接/Schema、事务状态、SQL 摘要、列身份、数据范围、截断和过期状态。网格、单元格详情、统计和图表共享快照，避免复制全量数据或静默重新执行查询。图表和统计须标明数据范围。仅加载当前页时，结果也只表示当前页。仅对已确认单表、具有可靠主键且满足版本检查条件的行提供类型感知编辑、最终确认、参数化提交、冲突反馈与独立读回。多层透视和列派生需单独评估。结果网格只保留常用操作，其余操作按需展开。

### 4. 执行计划与运维

Operlith 已有独立计划面板、原始文本回退、SQLite 计划解析和 MySQL、PostgreSQL 只读虚拟会话视图。[历史证据](testing/2026-12-29-workbench/01-workbench-evidence.md#p4)记录了 PostgreSQL 17.12、Linux ARM64 X11 和 SQLite 临时数据库的部分窗口验收。macOS 完整验收仍待补充。设计应复用已有能力。

SQLly [Database Tools](https://sqlly.app/docs/features/tools/database) 将活动、查询统计、索引、容量分析按数据库归属组织。其 [活动监控模块](https://github.com/sql-ly/sqlly/blob/4537769a4deafcaf025262238a455e53160a5750/client/apps/gpui/src/activity_monitor.rs) 明确单次刷新、代次、行上限和仅在可见时刷新。

建议从 Operlith 的虚拟视图演进为只读诊断页：当前会话、长查询、阻塞关系、索引使用、数据库/表空间。驱动声明是否支持、需要何种权限、何时更新，无法访问区别于空数据。隐藏和关闭标签停止自动刷新，保留最近有效结果及时间。实时诊断无需默认运行后台采样。查询计划展示实际或估算、来源引擎、树与原文、截断、可解释建议；不自动执行昂贵或可能改动数据的分析，也不自动执行索引建议。

相关 Operlith 源码：[计划结果](https://github.com/bruceblink/Operlith/blob/9819bc14ca295d474d16edddae54b585d5fec088/crates/operlith-tool-dbclient/src/views/result_panel/plan.rs)、[虚拟视图](https://github.com/bruceblink/Operlith/blob/9819bc14ca295d474d16edddae54b585d5fec088/crates/operlith-tool-dbclient/src/views/query_tab/virtual_view.rs)。

### 5. Schema 与数据工程

Operlith 已有 [SchemaDiagramPanel](https://github.com/bruceblink/Operlith/blob/9819bc14ca295d474d16edddae54b585d5fec088/crates/operlith-tool-dbclient/src/views/schema_diagram.rs#L68-L120)、表结构设计、[SchemaDiffDialog](https://github.com/bruceblink/Operlith/blob/9819bc14ca295d474d16edddae54b585d5fec088/crates/operlith-tool-dbclient/src/views/schema_diff_dialog.rs) 与 [DataSyncDialog](https://github.com/bruceblink/Operlith/blob/9819bc14ca295d474d16edddae54b585d5fec088/crates/operlith-tool-dbclient/src/views/data_sync_dialog.rs)。SQLly 的优势是关系图、可视查询、结构设计和同步等串成连续的操作。

交互范围包括从对象树或 SQL 跳转关系图、查询相关表、查看 DDL 与差异，以及由用户明确确认变更。Schema 快照可作为本地文件持久化。差异支持逐项分类和生成可审阅脚本。执行后读取真实元数据。跨引擎迁移、复杂数据同步和可视查询生成器需单独评估。各引擎的能力分别标明。

### 6. 安全与独立工作站差异

Operlith 的环境标签与生产只读保护已有真实实现：[ConnectionConfig](https://github.com/bruceblink/Operlith/blob/9819bc14ca295d474d16edddae54b585d5fec088/crates/operlith-domain/src/entities/connection.rs#L88-L92)、[SQL 执行边界](https://github.com/bruceblink/Operlith/blob/9819bc14ca295d474d16edddae54b585d5fec088/crates/operlith-infra-sql-shared/src/backend/execution.rs#L183-L191)。SQLly 的环境分类和清晰生产提示值得学习；**不建议为模仿 SQLly 增加默认生产写入解锁**。数据库本身的只读账号和权限是主要保护措施，UI 标识及客户端拦截只是附加措施。

独特价值是与 Operlith 其他工具共享工作区：从 API 请求或日志定位数据库问题、从 Git 中选择 SQL 脚本、从 SSH 连接建立受控数据库访问、保存结果证据。AI 与人共享明确授权的只读元数据和查询工具，默认只提供结构及本地合成数据。写入、DDL、导出敏感数据等保持用户明确审批；不自动执行 AI 生成语句。操作记录标注连接、语句类型、执行身份、状态、计数，不保存凭据或默认采集结果正文。

## 四、UI 产品设计：查询是工作流中心

不做首页堆叠卡片的仪表盘。数据库模块应直接进入上次工作区，连接未建立时显示最近连接与新建连接。借鉴 [SQLly Quick Start](https://sqlly.app/quick-start) 的工具分工，但保留 Operlith 视觉语言。

**桌面建议布局（概念，不代表已实现 UI）：**

- 外层侧栏：Operlith 工具导航，数据库选中。模块内连接浏览器支持收藏/最近/环境分组，树按需展开。对象搜索与全局命令入口快捷可达。
- 顶部：明确显示连接名称、环境、数据源、数据库、Schema、连接状态与只读标识。标签标题区分 Query、Table、Plan、Monitor；可见未保存标记、关闭和恢复。连接与标签的归属永不隐式变化。
- 中央：自适应编辑器，首要按钮为运行当前语句/选择、取消。次要功能（格式化、执行计划、模板、历史）放紧凑工具栏和命令面板。事务状态应始终可读，不以一串含混图标替代。
- 下部：当前结果视图切换，优先 Grid、计划、消息；后续增加详情、列统计、图表。固定头部、行号、键盘导航、虚拟滚动及分页；底部显示是否截断、执行耗时、当前页或已加载记录数、错误与取消状态。空结果、取消等待、驱动确实结束应不同。
- 右部：按需打开行详情、列属性、对象 DDL、诊断建议，不长期占据编辑区。窄窗口则改为抽屉或独立标签。不要让左右两侧的常驻面板挤压结果网格。
- 修改场景：明确对话框显示环境、库/表、定位条件、旧/新值、影响行数及事务状态。拒绝或失败保留草稿；确认后读回结果，不能用预览作为已提交证据。

UI 优先验收正常窗口 1008×672、1024×768、1440×900，700×640 紧凑模式；浅色与深色、长名称、完整工具栏、键盘和焦点、缩放及真实输入法。符合现有 DB-RED-01 至 DB-RED-07，不为了固定像素重做业务逻辑。实际像素质量需用原生窗口再确认。

## 五、设计范围与验收边界

DB-P 编号用于区分产品设计范围。执行顺序见[开发顺序](01-development-plan.md#开发顺序)，数据库范围见[数据库专项范围](01-development-plan.md#数据库专项范围)。各项验收见[数据库工作区](01-development-plan.md#数据库工作区)，历史测试与限制见[工作台历史证据](testing/2026-12-29-workbench/01-workbench-evidence.md#p4)。

- **DB-P0　SQL 编辑与补全。** 保留已有普通补全和 PostgreSQL 外键 JOIN 建议。Linux 隔离实测覆盖复合键、多关系、上下文切换及撤销。Mac ARM64 正式入口待验收。MySQL 扩展独立验证元数据、方言、权限失败与普通补全回退。CTE、子查询、方言诊断及 DDL 跳转需另行评估。
- **DB-P1　工作区与执行反馈。** 查询标签、连接和 Schema 归属、取消、事务、对象导航及计划树与原文已有实现。Linux 正式入口对对象定位、刷新、权限恢复、计划来源、取消后查询和事务回读已有定向证据。补验时检查迟到结果、失败保留草稿、实际执行确认及资源回收。
- **DB-P2　结果工作台。** 分页、排序与筛选、结构化值查看、按可见选中范围导出和结果比较已有 Linux 定向证据。核对 10k、100k 行、宽表、长文本、字节预算和独立回读。统计与图表如扩展，应绑定明确的结果快照，不静默重新查询。
- **DB-P3　数据库诊断。** 已有只读虚拟会话视图。活动、阻塞、慢查询、索引及容量按引擎能力分别评估。区分无权限、未启用与零结果，隐藏或关闭后停止采样。
- **DB-P4　Schema 与数据工程。** 关系图、结构差异和迁移已有 PostgreSQL、MySQL、SQLite 的 Linux 实库与窗口证据。保留脚本预览、确认、执行、失败回读及各引擎事务差异。扩展快照、跨引擎转换或数据同步前须明确类型映射和回退边界。
- **DB-P5　个人工作流与工具协同。** 先评估单工具内的项目查询库、参数化 SQL 和历史。跨工具草稿暂停排期，不是发布前提。默认只读，用户明确授权后才执行。轻量 Notebook 和报告需先核实结果范围与维护成本。

暂缓追求所有 SQLly 引擎、专属重型管理套件、云协作、完整建模和 Notebook、商业账户系统及 CPUI 改写。保留现有驱动、查询结果和权限边界。

性能复测固定硬件、显示、数据和 Release 配置，至少五轮区分 P50、P95、P99、峰值 RSS、滚动和资源回收。60 Hz 下 16.7 ms 帧预算和本地反馈 P95 ≤100 ms 为候选目标，须以实测判断。真实 PostgreSQL 使用已授权的隔离环境，TCP 测试需可直连环境，不接触生产。
