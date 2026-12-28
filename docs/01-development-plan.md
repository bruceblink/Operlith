# Operlith 主线设计与开发计划

当前以 `2cf45616` 的正式 GPUI 工作台为设计基线。P0 的 Debug 数据隔离与 Mac 五轮基线已验收。P1、P2 正在推进，其他独立任务可按下列顺序开展。

阅读导航　[产品设计](#产品设计) · [开发顺序](#开发顺序) · [UI 验收标准](#ui-验收标准) · [性能验收](#性能验收) · [本地能力与安全](#本地能力与安全)

## 1. 当前范围

- 面向开发者和系统工程师，支持本机诊断、连接、查询、编辑和交付。用户可以独立使用桌面工作台。获授权的 AI 客户端按能力逐项接入。
- 以现有 GPUI 正式入口和工具视图为基线。沿用锁定的 GPUI Kit 1.0.0 和 GPUI 0.3.0，复用领域接口、数据格式、连接配置与权限规则。正式入口使用 `cargo run --locked -p operlith-bin --bin operlith` 启动。
- 在 `main` 开发，优先在 Mac ARM64 本机验收。每个独立功能通过相关检查后单独提交并正常推送。无需监测 GitHub CI。
- 应用标识为 `app.likanug.operlith`。用户数据保留在本机。外部调用和数据出站默认关闭，敏感操作按资源授权。保留用户数据与回退路径，不自动迁移数据。
- 已装配数据库、API、Kafka、MQTT、Git、SSH、对象存储、容器、系统监控及平台支持的剪贴板。注册成功不代表连接、权限和操作已验收。
- Git 片段暂存与撤回、SQLite 权限恢复、SFTP 断线恢复和系统进程退出已有 Mac 检查。仅对应候选与操作的结果见[固定实窗记录](https://github.com/bruceblink/Operlith/blob/2e01dd6378917b0ee2f716175507cf8ed9144b6e/docs/11-v0-tool-inventory.md#mac-arm64-实窗复验)。当前切片仍需复验。
- Git、SQLite 和系统进程的固定负载分别见[Git 生成脚本](../scripts/git-test/generate-workload.py)、[SQLite 复验说明](../scripts/db-test/sqlite-workload.md)和[系统负载测试](../crates/operlith-tool-system/src/workspace/workload_tests.rs)。SFTP 写入能力检查和草稿恢复已有修复，真实服务仍按变更核验。
- Debug 测试入口已隔离数据库、日志和插件状态，跳过系统剪贴板与自动更新。系统监控使用 1k 合成进程样本。复验步骤见[开发入门指南](03-development-guide.md#正式入口的-debug-隔离验收)。

## 产品设计

### 工作台与品牌

- 左侧工具栏负责工具切换，设置固定在左下。工具总览支持搜索、分类、网格和列表。工具内的对象导航器可调整宽度或收起。顶栏显示当前位置和主题入口。
- 使用 Facet 标志，原生页眉图标与槽位均为 `32x32`。图标源为[应用 SVG](../scripts/icons/operlith.svg)、[浅色标志](../scripts/icons/operlith-mark-light.svg)和[深色标志](../scripts/icons/operlith-mark-dark.svg)。
- 原生窗口可调整尺寸。最小内容尺寸为 `1008x672`，默认内容尺寸为 `1440x810`。可用桌面不足时按比例缩小并保留边缘和标题栏空间，尺寸不低于最小值。macOS 保存内容区尺寸，避免重启时反复增加标题栏高度。保留桌面布局，主要操作在最小窗口内可达。
- 主导航默认按窗口逻辑宽度显示。宽度为 1008 至 1100 时使用 62 逻辑像素图标栏，超过 1100 时使用 196 逻辑像素图文栏。桌面窗口可拖动分隔线切换两种宽度，切换页面时保留选择。设置保留在左下，图标提供名称提示。分隔线悬停和拖动使用中性灰，键盘焦点保留独立焦点环。工具内部对象导航仍可独立收起。
- 用户操作围绕资源展开，显示工作空间、连接与环境、活跃标签和状态。最近使用与收藏分别记录。各工具保留领域动作和数据语义。

### 统一设计语言

- 复用[主题令牌](../crates/operlith-ui/src/theme.rs)、[工作区尺寸](../crates/operlith-ui/src/workbench.rs)和[共享组件](../crates/operlith-ui/src/workbench_components.rs)。工具栏最小高 32、标签栏高 30、密集行和状态栏高 26 逻辑像素。工具栏操作间距为 8，标题区间距为 12。面板标题使用 `text_sm` 半粗体，辅助说明使用 `text_xs`。
- 明暗主题使用同一组语义令牌，区分页面、面板、文字和图标层次。主操作使用低饱和强调色，选中行与标签使用选中背景，键盘焦点使用独立焦点环。减轻面板阴影。成功、警告、失败和信息同时使用文字或图标。图表颜色区分序列，状态色表达状态。
- 工具总览在主导航右侧可用区域内水平居中。标题、工具栏、计数、网格和列表共用左右边界。网格卡片始终从第一列开始排列，筛选后和末行也保持左对齐。卡片内图标和文字左对齐。其他工具页使用实际可用宽度，右边距为 24 逻辑像素。面板和表单不重复增加右侧留白。
- 每个上下文突出一个主要动作，低频操作放在带名称的菜单内。危险操作显示目标、影响、预览和确认，执行后回读结果。失败时保留输入，按实际状态提供重试。
- 区分空、加载、进度、成功、失败、取消、缺失、过期和不支持。停止等待可能留下后台任务，界面须说明实际状态。确认任务停止和资源回收后才报告取消成功。
- 表格固定表头，标明单位、排序方向和选择状态，支持双轴滚动。大列表按可见范围绘制。趋势显示时间范围、单位、量程和采样时刻。缺失样本留空并提示，局部热度辅以数值。
- 键盘可到达，焦点可见，关闭菜单和弹窗后归还焦点。验证输入法、可访问名称、读屏顺序、字体缩放和非拖动操作。窄窗口优先收起次要区域或换行，保留主要操作。
- 筛选、排序、刷新和异步切换保留对象身份与代次。迟到结果不得覆盖当前上下文。尽量保留草稿、滚动锚点和仍有效的选择。

### 工具职责

| 工具 | 资源与操作 |
|---|---|
| 数据库 | 连接、对象、查询标签、结果和事务。SQLite 以文件为资源，Redis 保留键和命令语义，MongoDB 保留数据库、集合和文档语义。 |
| API | 工作区、集合、环境和历史。编辑请求、发送并查看响应和断言。发送可能修改远端数据，清理历史单独处理。 |
| Kafka | 集群、Topic、分区和消费组。查询、生产消息和管理资源时保留集群身份，核对权限与结果。 |
| MQTT | Broker、主题、订阅和发布。显示连接与断开状态，本地服务和权限管理作为独立操作。 |
| Git | 仓库、分支、工作树、文件和差异。暂存与撤回后回读索引，核对未选变更。 |
| SSH/SFTP | 主机、终端、文件、转发和传输。覆盖前显示目标，断线后保留草稿和已知状态，回读后决定是否重试。 |
| 对象存储 | 账号、存储桶和对象路径。预览、上传、下载和删除按当前资源授权。 |
| 容器 | Engine、容器、镜像、网络和卷。显示资源详情、日志和操作结果。 |
| 系统监控 | 概览、CPU、内存、GPU、磁盘、网络、功耗、温度和进程。显示采样时间与平台支持情况，进程身份使用 PID 和启动时间。 |
| 剪贴板 | macOS 和 Windows 注册入口，Linux 不注册。采集开关控制历史采集。支持搜索、删除和粘贴本地历史。粘贴影响目标应用，删除影响历史。 |

### 参考设计与取舍

- [Arke 界面](https://github.com/Koimsurai/Arke/blob/cbfdc017cd677908ac17f17ef2affb103f664a15/.github/assets/hero.webp)提供路径、列表、预览和上下文菜单。借鉴范围内搜索、按需预览和操作反馈。[列表](https://github.com/Koimsurai/Arke/blob/cbfdc017cd677908ac17f17ef2affb103f664a15/crates/app/src/explorer/view/list.rs#L1178-L1222)使用 `uniform_list`，[排序](https://github.com/Koimsurai/Arke/blob/cbfdc017cd677908ac17f17ef2affb103f664a15/crates/app/src/explorer/sort_filter.rs#L190-L275)核对代次。Arke 使用 AGPL-3.0-only，借鉴方法时保留 Operlith 自有实现和资产。
- [Argus 界面](https://github.com/Ray-lea/Argus/blob/9d6378386e4282b36121cfcd450278d940eea484/docs/images/screenshot-light.png)将趋势、进程分组和局部热度放在同一视野。借鉴单位、量程和按需详情，保留现有导航。[进程模型](https://github.com/Ray-lea/Argus/blob/9d6378386e4282b36121cfcd450278d940eea484/crates/argus-view-logic/src/model/process_rows.rs#L41-L70)使用共享快照和索引，[表格](https://github.com/Ray-lea/Argus/blob/9d6378386e4282b36121cfcd450278d940eea484/src-gpui/src/frontend/tables/body.rs#L30-L98)处理可见行和辅助技术。Argus 使用 AGPL-3.0-or-later。
- [Argus 曲线](https://github.com/Ray-lea/Argus/blob/9d6378386e4282b36121cfcd450278d940eea484/docs/design/charts.md)和[性能场景](https://github.com/Ray-lea/Argus/blob/9d6378386e4282b36121cfcd450278d940eea484/docs/development/performance/scenarios.md)提供采样、局部更新和隐藏恢复的比较思路。采样与呈现分开，缺失读数保留间断。
- [Tabletist 网格](https://github.com/igor-alexandrov/tabletist/blob/635505df1fa5bae7d0438f07386958f7bfcca84d/src/ui/grid.rs#L1190-L1215)与[查询接入](https://github.com/igor-alexandrov/tabletist/blob/635505df1fa5bae7d0438f07386958f7bfcca84d/crates/tabletist-access/src/operations.rs#L1050-L1098)提供可见行、只读和限额参考。其界面使用 egui，许可证为 MIT。使用其内容前核查文件许可证并保留通知。

## 开发顺序

P0 先隔离测试数据，再采集安全的本机基线。P1 在现有工作台验证共用设计语言。P1 稳定后优先交付 P2、P3、P4。各领域验证可并行开展，各自验收后合入。P5 逐项推广。

### P0　保护本机数据并建立比较基线

1. [Debug 隔离入口](../crates/operlith-bin/src/startup_isolation.rs)核验专用目录。测试库使用固定测试密钥，日志和插件状态写入该目录。测试模式跳过系统剪贴板、媒体清理、采集、热键和自动更新。系统监控使用 1k 合成进程样本。正常启动保留原有装配行为。
2. [本机复验方法](03-development-guide.md#正式入口的-debug-隔离验收)使用临时 redb 和合成媒体复现原有清理风险。普通与隔离装配分支、密文重开和剪贴板构造均有回归测试。Mac 实窗复验确认主题和上次工具在重开后恢复，模拟用户目录保持不变。正常驱动不在真实用户目录上执行破坏性验收。
3. Release 忽略测试开关。正式入口验收使用已核实隔离的本机测试账号或环境。无法安全隔离时记录未测项目。

**Mac 基线**　2026-12-27，macOS 27.2.1、Apple M5 Pro ARM64、64 GiB、Rust 1.100.1。候选为 `ba4bc607` 加本次 P0 工作树改动。采样方法与命令见[性能复测](03-development-guide.md#98-性能复测)。排除并行编译和生成大仓库后的干扰复测，以下为每项五轮中位数。

| 测量范围 | 结果 |
|---|---|
| 未插桩 Release `ui-preview` 隔离入口，从进程启动到窗口创建回调 | 首页 208.429 ms，首轮 893.720 ms。1k / 10k 进程分别为 197.862 / 195.631 ms。15/15 次窗口创建、退出和临时目录清理通过 |
| SQLite 已预热驱动，101 行第一页 | 10k / 100k 数据分别为 0.824 / 0.843 ms |
| GPUI 离屏测试完整进程 | 工具搜索 / 打开为 15.006 / 11.513 ms。1k 可见表 / 10k 进程行处理为 32.115 / 45.952 ms。仅对 `gpui` 和 `gpui-macros` 开启测试断言 |
| 原版 Release Git 测试完整进程 | 片段暂存 / 撤回为 124.139 / 122.475 ms |
| 另批 Git 负载 | 1k / 10k / 100k 完整刷新为 11.967 / 25.724 / 181.747 ms。100k 单路径为 15.294 ms |
| 真实 Docker OpenSSH 9.2p1 | 16 MiB 断线、重试与回读完整用例为 26.298 s。服务已清理 |

Git 大负载与 SFTP 部分并行，单独记录。各项测量范围不同，不能直接横比。窗口回调不代表屏幕可见反馈或发布包表现。物理时延、40 分钟长稳和正式 Release 用户库启动未纳入本次结论。基线不代表性能目标已达标。

**P0 结论**　Debug 数据隔离和上述基线已在 Mac 验收。P1 使用相同任务和测量范围比较改动。失败时停止相关实窗测试，保留证据并修复隔离或退化原因。

### P1　统一工作台设计语言

1. 在工具发现、资源定位和任务反馈中统一导航、标题、工具栏、标签、列表与状态。保留左栏、左下设置和 Facet 标志。
2. 先用系统监控和 Git 流程验证共用控件、键盘焦点、快捷键、输入法、主题与辅助技术名称。长名称和最小窗口保留主要操作。
3. 记录无提示试用的路径、首次成功、返回寻找入口和重试次数。与 P0 相同任务比较，记录参与者和样本限制。

**通过条件**　关键任务成功率不降低，误入、重复输入、重试或耗时至少一项有证据改善。基线已最优的路径保持原有效率。缺少真实试用证据时，易用性结论保持待验收，其他独立开发可继续。

**已验证**　`a761c627` 包含首页和工具宽度对齐。Mac ARM64 实窗核对了三个规定尺寸及宽 1252 逻辑像素的窗口、导航拖动、主题和筛选。首页外层居中，卡片从第一列左对齐。截图位于 `target/p1-acceptance/polish/`。同批 UI、API 和入口测试共通过 525 项，忽略 3 项，日志位于 `target/p1-acceptance/aligned-final-test.log`。系统概览的实窗证据见 P2。

`badac4ac` 修复首页搜索后的键盘操作。Mac ARM64 在 1008×672、1024×768、1440×900 内容尺寸下，激活工作区后按 `⌘F` 搜索 `3`，回车打开云存储。按 `⌘0` 返回后保留 `3`，直接退格恢复全部 9 项。1024×768 首次出现 `n3`，清空重输一次后成功，额外字符的来源尚未确认。截图位于 `target/p1-acceptance/polish/keyboard-{1008x672,1024x768,1440x900}.png`。

搜索 `system` 后可打开系统监控并返回。无匹配或搜索「管理」匹配五项时，回车留在首页。首帧无焦点、自定义键覆盖和终端冲突通过 GPUI 测试。后台启动且未激活的窗口未能稳定接收首个按键，实窗测试需先激活。另见 `target/p1-acceptance/polish/first-key-return.png`。

全仓格式、源码大小、检查、严格 Clippy、测试及正式入口构建通过，工作区 3176 项通过，37 项忽略。日志位于 `target/p1-acceptance/mainline-first-frame.log`。

**待验收**　无提示用户试用和完整辅助技术验收仍未完成。现有实窗检查不构成易用性通过结论。

候选 `72f3f983` 的工作树仅有文档变更。两批各五轮测试进程耗时曾触发复查。随后用 `git archive` 分别导出 `4949bde4` 和 `0ee33bce`，以独立 Release 配置交替运行两批各五轮，并重复一次。1 万行进程、Git 暂存和撤回未触发复查。SQLite 100k 首屏仅第一批触发，后三批未复现。首页和 1k 进程的原测试操作已变化，不能直接比较。另在本机临时目录为两版附加相同的离屏测试代码，四批均未触发复查。记录位于 `target/p1-acceptance/matched-{01,02}.json`、对应负载日志和 `identical-{01,02}.json`。这些数据不包含屏幕可见时延，也不代表发布包性能。各任务耗时不能相加。

### P2　完善系统诊断

1. 从概览一次激活高占用进程，打开对应详情。一次返回恢复筛选、滚动和选择。PID 复用时清除旧选择。
2. 显示采样时间，区分缺失、过期、恢复和不支持。用 1k、10k 固定进程样本核对筛选、排序、滚动和资源回收。
3. 在 Mac 实窗使用自行启动的测试进程核对退出确认、结果和权限拒绝。

**通过条件**　详情不串进程，采样恢复状态正确，退出结果可核验。失败时保留可用采样并标记时间。

**当前切片**　概览进程行可打开对应进程详情，返回时恢复概览焦点和滚动位置。使用 PID 与启动时间核对进程身份。Mac ARM64 正式 Debug 隔离实窗使用合成进程数据，已核对概览打开详情并返回。截图位于本机 `target/p1-acceptance/process-detail.png`。状态栏显示距最近一次快照的时间，使用采集端单调时钟计算。缺少时钟时显示未知，恢复采样后更新状态。

`7464192b` 的 Mac Debug 实窗使用两个自有 `sleep` 进程。正常模式下取消结束请求后，两个进程仍在。确认后 PID 73676 退出，PID 73677 保留，关闭窗口后均已回收。测试用 `sandbox-exec` 仅限制应用进程发送信号。PID 72194、72195 的普通结束和强退均收到权限拒绝，界面继续采样。测试未修改系统权限。截图位于 `target/p2-acceptance/denied-verified.png`、`denied-kill.png` 和 `verified-exit.png`。

Mac 原生预览使用 10k 合成进程，已核对 PID 排序、键盘到达末行、按 PID 筛选，以及切换概览后保留筛选和进程选择。截图位于本机 `target/p2-acceptance/process-10k-last-row.png`。

**已验证**　基础系统包测试通过 124 项，系统工具测试通过 132 项。固定 1k、10k 样本的 GPUI 离屏测试核对选择、排序、滚动到底、隐藏和过期恢复。固定时钟测试核对采样时间。系统包全目标严格 Clippy 通过。Windows 仅完成协议测试。长期运行后的资源回收和可见反馈 P95 仍待核验，P2 整体验收尚未通过。

### P3　完善 Git 与 SSH/SFTP

1. 先交付 Git 路径定位、差异、片段暂存与撤回。用 1k、10k、100k 对象检查外部变更刷新、长路径筛选和选择稳定性。用 `git diff --cached` 和 `git diff` 核对索引和工作树。
2. SFTP 显示主机、路径、传输状态和写入能力。用隔离 OpenSSH 服务核对只读、取消、断线和显式重试。重连后重新检查权限。
3. 写入途中断线时显示结果未知。先回读远端内容，再由用户决定是否重试。无法核对时保留未知状态和草稿，避免自动重复写入。

**通过条件**　Git 索引与预期一致，SFTP 内容回读一致，失败和重试可解释。失败时停止后续写入并保留草稿。

**当前切片**　Mac ARM64 的 Git 原生预览使用 1k 合成仓库，已搜索长路径并打开差异，暂存和撤回指定片段。通过 `git diff --cached` 和 `git diff` 核对目标变化及其他文件保持原状。长路径提示已缩短，Mac 实窗核对了暂存反馈。完整路径可在差异页悬停查看。截图位于本机 `target/p1-acceptance/git-short-stage.png`。

`91a9fe13` 修复 SFTP 提交响应丢失后的处理。界面保留未知状态、目标和备份路径。编辑器允许继续修改草稿。回读核对完成前禁止保存。远程内容与原文件和草稿均不同时，继续禁用保存并保留提示。Mac 实窗通过隔离 OpenSSH 服务真实写入后注入首次应答丢失，再由独立连接修改远程文件。恢复内容一致并核查后，第二次保存成功，独立连接读回确认。截图位于 `target/p3-acceptance/final-unknown.png`、`final-conflict-persistent.png`、`final-recovered.png` 和 `final-second-save.png`。

**已验证**　SFTP 基础设施测试通过 68 项，工具测试通过 107 项，忽略 2 项。应用定向测试通过 48 项，严格 Clippy 通过。隔离 OpenSSH 服务在端口 59367 的恢复测试通过，耗时 26.94 秒。实窗测试使用端口 59413。测试资源已清理。Git 的 4 项真实驱动测试和 4 项选择测试通过。1k、10k、100k 合成仓库的 Release 功能基准各运行一轮并通过，日志位于 `target/p3-acceptance/git-1000-functional.log`、`target/p3-acceptance/git-10000-functional.log` 和 `target/p3-acceptance/git-100000-functional.log`。

Git Release 完整刷新在 1k、10k、100k 数据上的五轮中位数分别为 13.824、25.912、162.202 ms。复测分别为 11.756、25.720、167.744 ms。100k 单路径曾测得 19.989、25.056 ms，P0 为 15.294 ms，独立两批测得 23.364、21.298 ms，触发性能复查。历史日志位于 `target/p3-acceptance/git-*-five.log`、`git-*-repeat.log` 和本机 `/private/tmp/operlith-git-release-check.3hCy3u/batch-{1,2}.log`。

随后分别导出 `4949bde4`、`0ee33bce`，使用同一 100k 中文长路径负载按基线、候选、候选、基线运行，每批五轮。两个测试程序的 SHA-256 相同，运行前后 `git status --porcelain` 摘要一致。四批单路径中位数依次为 18.448、18.381、18.877、17.292 ms。相同产物仍有波动，尚不能确认性能改善或达标。完整刷新和单路径记录位于 `target/p3-acceptance/git-100000-matched.log`。

### P4　完善数据库查询与写入

1. 按本文的数据库验收矩阵核对连接、对象导航、查询标签、结果、事务与 DDL。优先修复影响真实操作的缺口。
2. 用 10k、100k 行隔离 SQLite 数据检查分页、宽表、长文本和字节预算。停止等待后核对驱动是否继续执行及同一连接的后续查询。旧结果不得覆盖新查询。
3. 写入前预览目标、差异和影响行数。缺少可靠定位键时禁用危险写入。MySQL、PostgreSQL、Redis 和 MongoDB 按实际协议核对权限、写入与回读。

**通过条件**　查询归属正确，资源预算有效，写入和事务有真实回读。失败时保留输入和错误，隔离故障连接。

**当前切片**　SQLite 驱动取消测试通过 4 项，覆盖执行中取消和同一连接后续查询。真实服务使用 `scripts/db-test` 的隔离数据，MySQL 8.4、PostgreSQL 17、Redis 7 和 MongoDB 8.2 的 `make _db-test-test` 共通过 186 项，包含 MySQL 和 PostgreSQL 取消测试。测试结束后已清理临时容器、卷和凭据。

10k、100k SQLite 固定数据已生成并核验摘要。真实驱动分页、64 KiB 字节预算和后续查询通过。日志位于 `target/p4-acceptance/workload.log` 和 `target/p4-acceptance/driver-workload.log`。

Mac 原生预览连接 100k SQLite 数据库，已核对翻页、返回和单元格写入预览。确认框显示连接、表、`id` 及修改前后的值。确认后通过独立连接读回数据，恢复原值并复核摘要。最新实窗取消反馈区分已请求取消和客户端停止等待，日志确认查询中断，随后 `SELECT 42` 成功。临时会话表写入 17 后回滚，回读为 0 行。写入 29 后提交，回读为 1 行且值为 29。截图位于 `target/p4-acceptance/after-cancel-current.png`、`tx-pending.png`、`tx-rolled-back.png` 和 `tx-committed.png`。

Mac 实窗已核对 100k 数据的表树、第二页第 101 至 200 行和最后一列 `archived_at`。截图位于 `target/p4-acceptance/workload-tree.png`、`workload-page2.png` 和 `wide-end-both.png`。

`418e21a5` 修复表结构预览的窗口定位。Mac 实窗在 1200 × 839 内容区核对 `main.workload` 建表语句完整居中显示、刷新、滚动到底和关闭。复制通过离屏测试。截图位于 `target/p4-acceptance/ddl-final-refresh.png`、`ddl-final-bottom.png` 和 `ddl-final-closed.png`。

SQLite 驱动取消修复已提交为 `4d80dd74`。单元格写入预览与过期确认检查已提交为 `6ebc7894`。PostgreSQL 取消信号检查已提交为 `04228cd1`，指定隔离测试分支上的 PostgreSQL 19.0 使用 SQLx 和 TLS `verify-full` 经 TCP 通过连接及取消测试，共 3 项。

`1149febc` 修复筛选提示对齐与裁切。Mac 1200 × 839 内容区实窗核对明暗主题和编辑器开关，提示左边距均为 13 逻辑像素。列筛选输入 `label,status`，在 `WHERE` 后输入 `id <= 3` 并按回车，得到 2 列 3 行。分别清空后恢复 100k 行。截图位于 `target/p4-acceptance/filter-final-light.png`、`filter-final-light-detail.png`、`filters-dark.png` 和 `filter-live-result.png`。

`72f3f983` 保护手动事务中的查询和 COUNT。两者没有独立取消句柄，结果返回前禁用提交和回滚，禁止替换 SQL 或切换连接及 Schema。键盘修改草稿时清除旧表目标。Mac 实窗在 100k 聚合查询和统计期间核对禁用状态，完成后可回滚。真正中断手动事务中的查询仍不支持。截图位于 `target/p4-acceptance/transaction-final-running.png`、`transaction-final-readback.png` 和 `transaction-final-ready.png`。

`db44b74e` 在事务回滚后单独显示结果失效。点击查看编辑器可恢复 SQL 和编辑器，不重新执行查询。Mac ARM64 实窗使用隔离的 100k SQLite 数据核对回滚后按钮、标签栏与侧栏开关同步，以及切换标签后保留失效提示。截图位于 `target/p4-acceptance/stale-editor-synced.png`。

DBClient 404 项测试和严格 Clippy 通过，日志位于 `target/p4-acceptance/database-final.log`。SQLite 取消回归日志位于 `target/p4-acceptance/cancellation-revalidated.log`。DB-RED-01 至 DB-RED-07 的完整实窗验收仍需逐项核对。

`DB-RED-04` 的虚拟视图使用独立只读标签。标签执行驱动提供的固定查询，分页、统计和取消沿用查询工作区。刷新不写入普通查询历史或 SQL 草稿。重复打开复用标签，切换连接时关闭旧虚拟标签。普通查询继续使用原有编辑路径。

隔离 Docker MySQL 8.4.13 的受限账号用于 GPUI 离屏验收。测试覆盖 1008×672、1024×768、1440×900 内容尺寸，以及 700×640 紧凑对象对话框。测试核对真实会话行、刷新后结果更新、对象组状态保留、重复打开、返回草稿、控件布局和危险编辑入口隐藏。日志位于 `target/p4-acceptance/virtual-p4-mysql.log`。测试容器及其数据卷已清理。

全仓格式、源码大小、检查、严格 Clippy、构建和测试通过。全仓测试 3198 项通过，40 项忽略。另行启用的 MySQL 离屏验收 1 项通过。联合日志位于 `target/p4-acceptance/virtual-p4-verified.log`。

本轮以生产代码 `343b4f4c` 为候选版本。隔离 Docker `postgres:17-alpine`（PostgreSQL 17.12）使用受限普通账号。`cargo test --locked -p operlith-tool-dbclient --lib postgres_virtual_sessions_preserve_draft -- --ignored --test-threads=1` 通过 1 项，覆盖 700×640、1008×672、1024×768、1440×900，核对真实会话行、刷新、对象树、重复打开、草稿保留和只读限制。`cargo test --locked -p operlith-infra-postgres --test virtual_views -- --include-ignored --test-threads=1` 通过 4 项，核对受限账号、分页、刷新、类型和生产连接写入拦截。`cargo test --locked -p operlith-tool-dbclient --lib` 通过 425 项，忽略 2 项。

本次专属 PostgreSQL 容器、网络和数据卷已清理并核验。

`343b4f4c` 的正式组件已在 Linux ARM64 X11/Xvfb 隔离原生窗口通过验证。使用 PostgreSQL 17.12 受限账号，在 1008×672、1024×768、1440×900 分别操作连接、打开只读 sessions 标签、查看真实会话、刷新并切回，SQL 草稿保持完整。截图位于 `target/p4-acceptance/postgres-virtual-x11-{1008,1024,1440}-{virtual,refreshed,draft-restored}.png`。

该窗口由 `ui-preview` 使用正式 Shell、DbClientView、ConnectionSession 和真实 PostgresDriver。预览配置仅在隔离环境内调整。macOS 原生窗口和完整正式入口仍待验收。

MySQL 8.4.13 受限账号的 UI 离屏测试和驱动测试各通过 1 项，专属服务已清理。其余 P4 项目仍需逐项验收。

### P5　推广与长期运行

**已验证**　`9a8ef580` 修复 gRPC 导入迟到结果覆盖当前请求的问题。API 测试 72 项通过，忽略 3 项。隔离 Docker HTTP 和 gRPC 服务上的 3 项集成测试通过，服务已清理。日志位于 `target/p5-acceptance/grpc-guard-checked.log` 和 `grpc-current.log`。

Docker Mosquitto 2.0.20 在端口 18883 通过 MQTT 3.1.1、5.0 连接及消息收发、背压重试和取消测试，共 4 项。`0a5af919` 覆盖 Kafka 分页与端点移除。Kafka 4.0.0 和 Connect 4.0.0 在端口 61105、61106 通过 51 个分区的消费组 Offset 回读和 Connect REST 测试，各 1 项。GPUI 离屏测试使用该快照核对翻页、返回和可选端点移除，共 2 项。Kafka 操作尚未取得实窗结论。日志位于 `target/p5-acceptance/mqtt-live.log`、`kafka-pagination-checked.log`、`kafka-connect-real.log` 和 `kafka-gpui-checked.log`。

Mac 本机 Docker 29.10.1 通过原生 socket 只读查询。隔离 Registry 端口 63346 通过摘要和读取测试各 1 项。RustFS 的 S3 兼容服务在端口 62832 通过上传、下载、拒绝覆盖、只读和清理测试。COS、OSS 尚未通过这些测试。插件在端口 61834、61843 的隔离 HTTPS 服务上通过目录和下载测试，生产证书信任链仍待核验。工作区测试包含真实测试插件进程的启动、调用和退出。上述测试服务已清理。日志位于 `target/p5-acceptance/docker-readonly.log`、`registry-live.log`、`s3-live.log`、`plugin-https.log` 和 `target/p1-acceptance/workspace-all-current.log`。

其余工具的实窗验收和长期运行仍需按下列范围完成。

1. 逐项处理 API、Kafka、MQTT 的连接切换、消息或请求结果、取消和失败。真实服务核验 Kafka 消费组分页与可选端点移除。
2. 再处理容器、对象存储、剪贴板的资源定位、权限、回读和恢复。插件实际执行与隔离 HTTPS 分别验收。
3. 检查持续运行时内存、CPU、采样频率、任务退出和资源回收。发布前按[桌面发布规范](06-desktop-release.md)核验安装、升级、回退、签名、校验和及更新清单。发布需单独授权。

**通过条件**　真实流程、失败恢复和回读通过，长期运行没有未解释的资源增长。未通过的工具保留原有入口，记录阻塞项。

## 本地能力与安全

按[本地能力安全规范](09-local-capability-security.md)推进。外部能力未通过独立验收时保持关闭。

- J1-A 冻结独立 Worker 签名清单、发布身份、密钥轮换、回滚及 Linux 首期保管方案，验证安装字节、句柄移交、取消和后代回收。
- J1-B 在 J1-A 通过后验证隔离 Git 只读能力、路径身份、无网络和预算。
- J2 在 J1-B 通过后实现独立存储所有者和版本化能力目录，依次验证只读 CLI、IPC、MCP 的身份、恢复与回读。
- J3 在 J2 的本地调用通过后验证审批、资源范围、撤销、审计、幂等和期限。写入须明确审批并回读结果。
- J4 在 J3 通过后验证实际外部客户端。设备配对、远程会话和数据出站分别授权。
- J5 仅在结构化接口不足时研究受控桌面操作，验证锁屏、接管和撤销后的停止与回收。
- J6 将通过验证的授权、取消、结果和审批反馈接入正式工作台。

## UI 验收标准

GPUI 离屏测试可自动执行。真实桌面端到端验收仅在独立桌面会话或隔离测试设备后台执行，避免抢占使用中的桌面、焦点、鼠标、键盘和剪贴板。缺少隔离环境时，记录实窗验收未执行，继续保留原有实窗验收标准。

使用隔离数据和实际入口。候选与基线采用相同任务、数据与输入方式，记录成功次数、总次数、操作步数、重试、耗时、失败原因与证据位置。

| 任务 | 核对内容 |
|---|---|
| 发现工具 | 搜索并打开指定工具，键盘返回总览，检查空结果、焦点、当前工具和左下设置入口。 |
| 系统诊断 | 一次激活高占用进程，一次返回，保留筛选、滚动和选择。退出或 PID 复用时清除旧选择并说明原因。 |
| Git | 搜索长路径，查看差异，暂存并撤回指定片段。回读索引与工作区，确认其他改动未变化。 |
| SFTP | 浏览、编辑并模拟断线。提交前取消须停止提交，提交后结果未知时先回读再决定是否重试。 |
| 数据库 | 启动慢查询后停止等待并切换标签或连接。检查旧结果隔离、驱动执行状态和同一连接的后续查询。 |

检查明暗主题、DPI 和字体缩放、长名称、权限错误、断线、重试与危险操作确认。分别验证输入法组合、提交和取消，以及 VoiceOver 控件名称与焦点顺序。用鼠标、键盘和非拖动路径完成主要操作。文字对比至少 4.5:1，大字和关键控件边界至少 3:1。状态同时提供文字或图标。

| 逻辑窗口尺寸 | 核对内容 |
|---|---|
| `1008x672` | 最小主窗口的侧栏、工具栏、网格双轴滚动、分页及弹窗输入、关闭、滚动与错误提示。 |
| `1024x768` | 左中右分区、标签、查询工具栏与结果网格。 |
| `1440x900` | 工具密度、完整工具栏、对象树与多列结果。 |

控件越界、文字遮挡、操作不可达、上下文丢失或列无法滚到末尾均为失败。每个 UI 切片覆盖三个尺寸。弹窗在最小主窗口内检查。

### 数据库工作区

每项均须有对应操作证据。任一区域缺少证据时，数据库窗口整体验收不能标为通过。

| 编号 | 最低功能和验收动作 |
|---|---|
| `DB-RED-01` | 连接行显示名称、类型、状态和环境。选择、展开、刷新、重连和右键动作可用。断开保留名称和重试入口。 |
| `DB-RED-02` | 按 Schema 和表分组，显示数量及 columns、keys、indexes、triggers。支持搜索、收藏、最近访问和双击打开。刷新保留旧树，完成后数量正确。 |
| `DB-RED-03` | Server Objects 按需读取真实服务级对象，区分权限错误、空结果和加载失败，提供解释与重试。 |
| `DB-RED-04` | Virtual views 打开只读 sessions 等虚拟对象。图标与权限区别于真实表，刷新不影响表树，不显示危险编辑动作。 |
| `DB-RED-05` | 查询与结果工作区显示标签、连接和 Schema、工具栏、WHERE/ORDER BY、虚拟网格、双轴滚动、页码和状态。取消、切换和排序后上下文正确。 |
| `DB-RED-06` | `Tx: Auto` 显示自动或手动事务状态。支持开始、提交、回滚并回读。失败保留草稿和原因，不支持时说明原因。 |
| `DB-RED-07` | `DDL` 支持查看、复制、刷新。分析、差异和迁移分别核对脚本、人工确认与执行后元数据。 |

查询控制台保留与驱动能力匹配的编辑、运行、停止、历史、事务、DDL、搜索、过滤、刷新、复制、导入导出和设置。网格支持稳定表头、行号、列宽、排序、列过滤、分页、单元格查看、复制和虚拟化。未加载的数据须明确标记。可编辑结果显示未提交状态和影响行数，缺少可靠行定位键时禁用危险写入。DDL、执行计划、Schema Diagram、差异和迁移各有独立结果视图，解析失败保留原始文本。

### 故障、安全与证据

- 使用隔离资源模拟断线、权限变化、超时和服务重启。切换连接、关闭工作区和取消后，旧任务不得更新新上下文。核对仍在执行的任务与句柄。
- GPUI 离屏测试检查布局、命中、焦点和状态转换。原生窗口检查真实连接、点击、滚动、编辑、输入法和辅助技术。每个 UI 切片至少保存一张与具体验收步骤对应的真实窗口截图。两类证据分别记录。Computer Use 不可用时说明原因和未覆盖范围。
- 需要本机 Docker 服务时，记录服务名、镜像版本、端口、健康状态与清理结果。真实服务核对读写、取消、恢复和回读。历史 `known_hosts` 数据恢复仍开放，见[原始报告](testing/2026-10-06-ui-integration-test-report.md#ssh-清理事故与恢复状态)。未经授权不操作用户文件。
- 每次记录候选与基线提交、工作树状态、构建命令、设备与系统、显示设置、隔离目录、数据规模、步骤、实际结果、日志或截图位置。证据须脱敏，列出未验证事项。结论分为通过、失败、未执行和不适用，附原因与复验条件。失败时保留证据，修复或回退对应切片。

## 性能验收

- 固定相同 Release 配置、数据、操作脚本、设备、系统、刷新率、DPI 和采样方式。基线与候选各至少五轮。分开记录冷启动、热启动、交互 P50/P95/P99、峰值 RSS、CPU/GPU、帧时间与资源回收。样本不足时记录最大值和限制。
- Git 或文件对象使用 1k、10k、100k 项，检查首屏、筛选、刷新、选择和取消。系统进程使用 1k、10k 样本，检查滚动、排序、采样新鲜度和隐藏恢复。AI 并发读取不得额外触发全量采样。
- 数据库使用隔离数据覆盖 10k、100k 行、宽表、长文本和慢查询。核对分页、内存上限、取消与连接回收。未经授权的写入、超量输出和越权字段须拒绝。
- 60 Hz 下 16.7 ms 帧预算和本地反馈 P95 ≤100 ms 是候选目标。事件接收、处理、绘制提交与实际可见时间分别记录。可见时延需合成器记录或同步高帧率录像，缺失时注明限制。
- 采样前约定可接受变化范围。首轮建议候选五轮中至少四轮高于基线中位数，且候选中位数增幅超过基线极差与基线中位数 10% 中的较大值时复测。复查后台负载和采样条件，仍可重复的退化须暂停该切片。
- Mac ARM64 首轮建议空闲 5 分钟，固定监控负载运行 30 分钟，每分钟记录内存、句柄、任务、CPU 和采样次数，期间完成 20 次工具或标签切换。关闭工作区后观察 5 分钟。内存上限可先用空闲中位数加 32 MiB 或 10% 中的较大值，其他范围按基线波动预先约定。崩溃、误写和结果串用须为零。发布前按受影响功能开展更长时间检查。

## 构建与回退

本轮全仓 `cargo fmt-check`、`bash scripts/check-source-size.sh`、`cargo check-all`、`cargo clippy-all`、`cargo test-all` 和 `git diff --check` 均通过。测试通过 3165 项，忽略 37 项。日志位于 `target/p1-acceptance/full-verified.log`。需单独启用的真实服务测试以各项记录为准。

- Rust 改动运行 `cargo fmt --all -- --check`、`cargo check-all`、`cargo clippy-all`、相关测试、`cargo test-all`、`bash scripts/check-source-size.sh` 和 `git diff --check`。
- 正式入口构建使用 `cargo build --locked -p operlith-bin --bin operlith`。[系统负载测试](../crates/operlith-tool-system/src/workspace/workload_tests.rs)使用 `cargo test --locked -p operlith-tool-system workload -- --test-threads=1`。SQLite 显式负载使用[复验说明](../scripts/db-test/sqlite-workload.md)中的两个隔离数据库路径。
- [SFTP 恢复测试](../crates/operlith-tool-ssh/src/views/render_test/sftp_recovery_tests.rs)使用 `python3 scripts/ssh-test/recovery-test.py`，记录服务版本、端口和清理结果。Windows x64 和 Linux x86_64 的原生结果按平台单独确认。
