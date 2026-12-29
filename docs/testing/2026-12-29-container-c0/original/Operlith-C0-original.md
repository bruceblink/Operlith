# Operlith C0 容器工作台源码审计与演进设计

历史研究原稿，基线为 `352e4835b6758efa9af556b6867fc255430c4500`。本归档仅规范中文用语和来源链接。原稿 SHA-256 为 `bf3c2eee8c137fa2a8d829f6751c4df430119bb62d07e843ba8fe80944d6b1f6`。原稿的证据范围和待验收结论保持不变。后续基线的验证见 [C0 证据记录](../03-evidence.md)。

日期：2026-12-29（UTC+8）。状态：**静态源码审计及独立机制实验已执行；C0 完整验收待补验**。本报告为评审草案，不冻结设计，不修改远程仓库及定时任务。

## 1. 结论与范围

Operlith 不宜重写容器模块。应继承现有领域模型、应用服务、Docker 与 Registry 适配、GPUI Kit 原生 UI、redb、Workspace 装配和本地凭据策略。重心应从资源查看提升至可靠的资源状态同步、应用生命周期与 Compose 工作台，之后再增加跨工具协同和 Podman。

本轮以 GitHub 连接器只读取得默认分支 HEAD、递归树及固定提交文件。69 个文件返回的 blob 标识与对应树条目一致（详见 JSON 清单）。这些是连接器返回的完整文本证据标识，未执行本地 Git 对象哈希复算或全仓构建。对照项目为重点路径抽样，不是全仓审计。直接 Git 访问因证书链错误失败，未关闭证书验证。当前执行环境缺少 Cargo、Rust 和 Docker。没有运行项目自身 Rust 测试、真实引擎、原生 GUI 或 CI。独立 Python 实验 8 项通过，仅证明实验模型。

## 2. 固定源码版本

以下提交均与查询时默认分支 HEAD 一致。详细路径、blob SHA 和链接在证据清单。

- [Operlith main](https://github.com/bruceblink/Operlith/commit/352e4835b6758efa9af556b6867fc255430c4500)：352e4835b6758efa9af556b6867fc255430c4500
- [Podman Desktop main](https://github.com/podman-desktop/podman-desktop/commit/b0c8a67f85ec7163a3f9a0850192abc2cf21a2ac)：b0c8a67f85ec7163a3f9a0850192abc2cf21a2ac
- [Portainer release/2.45](https://github.com/portainer/portainer/commit/8c2f7164747030c85ad0e183810e32e4cea38861)：8c2f7164747030c85ad0e183810e32e4cea38861
- [Dockge master](https://github.com/louislam/dockge/commit/0329dabb5003f206d4fd9f7403a6af26d7138497)：0329dabb5003f206d4fd9f7403a6af26d7138497
- [Bollard master](https://github.com/fussybeaver/bollard/commit/18aaad086e1ff2cd1c4c8d748ac3d1fff17746b6)：18aaad086e1ff2cd1c4c8d748ac3d1fff17746b6
- [Docker Compose main](https://github.com/docker/compose/commit/051fa5e1c71ba3e3e97d99b890c2620ef40b4f0c)：051fa5e1c71ba3e3e97d99b890c2620ef40b4f0c
- [Lazydocker master](https://github.com/jesseduffield/lazydocker/commit/596fd59df6b088bb1e38c5bb08cd4fbf28b3ebfb)：596fd59df6b088bb1e38c5bb08cd4fbf28b3ebfb

Bollard 上游 HEAD 仅供能力对照，不等同于 Operlith 锁文件中的发行版。Cargo.lock 实际锁定 Bollard 0.21.1、GPUI Kit 1.0.0、redb 3.1.3、Tokio 1.54.2、smol 2.0.2、async-channel 1.9.0 与 2.5.0。保留这些基线；依赖变更另行评审。

## 3. Operlith 现状与证据矩阵

以下路径均相对于固定 Operlith 提交。证据标记：F=源码事实，R=静态推断或风险，D=设计建议，U=未验证。完整链接在 source-manifest.json。

### 3.1 产品与架构
- F：docs/01-development-plan.md:26,63,234 已确认装配容器工具和资源查询，并列出后续权限、回读与恢复工作。不能把数据库隔离测试视为容器模块验收。
- F：docs/02-architecture.md:175–202 明确 Engine 和 Registry 是分别连接的服务。crates/operlith-bin/src/composition.rs:245–251,492–502 装配 ContainerService/DockerDriver 和 ContainerRegistryService/RegistryHttpDriver。
- D：扩展现有 crate，不建设平行领域模型或新 UI 框架。产品入口仍为 Operlith 容器工作区。积累共享能力后再考虑抽取公共组件。

### 3.2 资源与生命周期
- F：crates/operlith-domain/src/traits/container_driver.rs:33–177 提供连接、概览、容器/镜像/网络/卷的列表和详情、容器指标及日志、镜像写操作。没有容器创建、启动、停止、重启、删除的接口，也没有网络/卷写操作接口。
- F：crates/operlith-infra-container-docker/src/lib.rs:409–527 实现镜像拉取、标记、推送、删除。不能由此推断 UI 已完整开放镜像操作。crates/operlith-tool-container/src/view.rs:216–245 描述概览、容器、镜像、网络、卷、日志、Registry 七个分区。
- F：同驱动 208–228 获取全量容器清单后限量、搜索、分页。域模型 15–30 设置资源和日志上限。驱动 1034–1044 的响应尺寸检查在序列化之后。
- R：资源上限可能隐藏匹配项；全量响应与重复 JSON 转换存在成本。当前单页 UI query 固定 page=1（view.rs:1279–1284），应验证是否能遍历全量资源。建议服务端过滤、明确截断状态和实际分页，避免承诺引擎支持原生偏移分页。
- D：先补齐容器生命周期与受控镜像写入，网络及卷写操作独立切片。使用操作预览、明确确认、结果回读，不自研引擎。

### 3.3 实时状态与连接恢复
- F：view.rs:499–559 是按分区刷新，先清空资源，再异步获取；请求编号拒绝迟到结果。1287–1318 共享编号并取消日志/指标。尚未在已读取容器接口与主驱动中见到 Engine events 订阅或自动重连状态协调器。
- R：编号有效隔离旧结果，但共享编号会使相互独立的请求互相失效；刷新清空视图可能降低体验。列表和详情的 detach 并不代表已经可控取消。
- D：每个端点会话持有独立 snapshot epoch、资源查询 generation 和订阅。事件作为失效提示，合并更新时回读资源，不假设事件完整、严格有序或永久可重放。断线、队列溢出、重连时重建快照，低频校准；UI 明确显示 stale、syncing、disconnected、ready。保留上次已知快照，运行状态以引擎回读为准。

### 3.4 日志、背压与任务生命周期
- F：view.rs:934–1009 使用容量 128 的有界 channel；驱动 1063–1085 遇到背压时延迟 25 毫秒并重复投递，支持取消和 sink 已关闭。view.rs:1163–1215 暂停窗口和展示窗口均受 5000 行、2 MiB 字节限制，并计数淘汰。已有机制应继承。
- F：container_log_follow.rs:13–41 在进入 UI sink 前进行逐行敏感标记过滤。驱动 1097–1137 按 stdout/stderr 等分别组装日志行。view.rs:1012–1023 停止跟随后保留当前窗口。
- R：channel 限制条数不是字节；批次组装和单条过大输入应补验内存上界。UTF-8 每帧独立有损解码可能在帧恰好跨多字节字符时出现替换字符；Bollard 锁定版本的帧边界尚未实测，不能判定真实缺陷。每行 notify 和 Vec 前端删除有潜在性能成本。队列尾部与结束通知存在需要实测的竞争。
- F：驱动 99–131 每次 connect_and 在 smol::unblock 中新建 current-thread Tokio runtime 并协商 API。view.rs:965–1009 reader 和 receiver 分别 detach；1289–1310 通过 atomic flag 取消部分请求。
- R：频繁重建 runtime 和版本协商可能带来额外开销；未取得窗口销毁后所有任务完成的运行时证据。不可把客户端取消等同于远程操作已撤销。
- D：建立每个端点的受控会话，复用现有 Tokio/smol 桥接，持有任务句柄、取消信号和资源预算，窗口退出触发有界关闭；日志批量刷新、增量 UTF-8 解码、按字节计量、尾部 drain 完成后终态通知。保留明确淘汰计数，不承诺日志永不丢失。

### 3.5 指标与可观测性
- F：驱动 244–270 使用 one-shot stats；1472–1520 计算 CPU、内存、网络字节；UI 829–872 保存至多 20 个样本。
- R：不是持续采集系统；不同引擎/平台的内存占用语义与 CPU 基准应通过实测确认。缺失指标应显示未知，不填零。
- D：按可见性订阅指标，统一时间戳、单位和采样策略；限速、断线标记、聚合计算、历史窗口。支持明确的采样间隔/样本年龄。与系统监控共享展示组件但不混用宿主机和容器指标。

### 3.6 Compose 与多引擎
- F：域实体 ContainerPlatform 仅 Docker、Kubernetes（container.rs:54–71）；应用 249–255 显式拒绝 Kubernetes，并引用 CMT-007。未发现 Compose 一级对象或 Podman 适配接口。
- D：与现有 CMT 编号对齐，不覆盖既定 Kubernetes 路线。Compose 成为应用级视图。采用官方 Compose CLI 处理配置验证与编排。区分受管配置、本地发现、远端仅观察三类来源；没有配置文件、工作目录或确认的目标端点，不开放重建、修改配置等动作。
- D：Docker 优先；Podman 初期只通过独立能力探测验证兼容 API，确有必要再加原生适配器。能力由后端声明，不为追求统一而抹平语义差异。Kubernetes 不纳入本专项初始开发。

### 3.7 连接、Registry、权限和跨工具
- F：container.rs:74–112 新连接默认只读；驱动 57–83 拒绝明文 TCP/HTTP，支持 Unix socket、Windows named pipe、SSH、HTTPS；86–96 Windows SSH 单独适配，其他使用 Bollard host。UI 1582–1590 读取 DOCKER_HOST。应用 154–204、驱动 416–419、743–756 对镜像写操作设只读门。容器详情 1428–1433 仅保留环境变量键名。Registry 的独立驱动与测试提供现有鉴权、分页、清单查询基础。
- R：只读客户端策略不是服务端权限隔离；继续保留用户明确授权并依赖服务端策略。TLS 证书及 SSH 主机身份验证、连接配置持久化、多端点并发需要实测。基于关键词的日志脱敏不是完整秘密检测；不要自动转存日志或凭据。无证据支持现有完整跨工具自动联动。
- D：复用共享连接配置和系统凭据策略，但使用类型化端点身份和明确来源；操作策略统一由应用服务实施，不依赖 UI 隐藏。连接、数据库/API/Git/SSH/消息系统的关联先形成用户可审阅草稿，不自动连接、不自动提取凭据。远端默认只读，不依靠裸露的远程 API。
- D：对管理人员暴露的危险操作采用影响预览和显式确认；操作日志只保留最小必要元数据、无明文秘密。发生超时/断线标为 UnknownOutcome，进行只读核对，不自动重复写操作。

## 4. 六项目对照研究

以下均为固定提交的抽样源码证据。采用机制设计，不复制代码。SPDX 与许可结论依据根 LICENSE，第三方子模块和依赖仍需专项审计。
- Podman Desktop（Apache-2.0）：packages/main/src/plugin/container-registry.ts:140–147,187,203–238 显示 provider 映射、事件通知及失败重试参数；extensions/compose/src/handler.ts 与 cli-run.ts 管理 Compose 工具集成。吸收会话/能力抽象与事件分发，不引入 Electron 或完整插件生态。
- Portainer（根 LICENSE 为 zlib 风格条款，不能据此推断所有企业功能授权）：api/docker/client/client.go:51–124 区分本地、TCP 和代理客户端；api/exec/compose_stack.go:37–127 封装有上下文的 Stack 生命周期。吸收端点与应用边界，不建设中心化多租户平台；不移植未经许可确认的企业代码。
- Dockge（MIT）：backend/stack.ts:44–53,93–126,136–207,263–336 识别 Compose 文件、读配置、运行官方命令、聚合 Stack 状态；backend/terminal.ts:115–148 持有终端进程。吸收配置来源和命令输出模型；本项目应独立设计原子文件更新与版本冲突，不照搬直接写文件。
- Bollard（Apache-2.0）：src/system.rs:212–244 提供 events 流；src/container.rs:264–453 提供列表和生命周期 API，567–589 提供 attach 输出。优先验证锁定版本对应接口，保持 Rust async 客户端；不将上游 HEAD 当作已编译依赖。
- Docker Compose（Apache-2.0）：pkg/compose/up.go:48–72,101–211 显示计划、执行和等待；262–409 交互式任务与事件；pkg/compose/logs.go:34–78 独立流服务。使用官方 CLI 作为编排规范实现，不重写依赖、重建、退出语义。
- Lazydocker（MIT）：pkg/commands/container_stats.go:138–189 指标计算和历史；pkg/gui/container_logs.go:19–41,66–118 按上下文控制日志任务。吸收指标时间窗口及任务取消，不照搬终端界面。

根许可初步与 Operlith GPL-3.0-only 设计方向不冲突，但不是法律意见，也不覆盖每个文件、专有功能或打包依赖；正式引入前核查实际版本 SPDX、NOTICE、传递依赖。

## 5. 目标产品和总体架构

产品为本地优先的容器与 Compose 应用工作台，优先开发者日常工作流。不是 Docker Desktop 替代运行环境，不自行启动 VM 或运行内核容器。

逻辑依赖（不预设新增 crate）：
1. GPUI Kit 工作区：环境切换、应用、容器、镜像、网络、卷、日志、指标、仓库；统一导航及既有主题。
2. operlith-app：端点会话、资源协调器、任务监督、受控操作、Compose 应用服务、跨工具草稿。
3. operlith-domain：端点身份、能力集合、资源键（端点+类型+原始 ID）、快照新鲜度、操作状态和错误约定。
4. operlith-infra-container-docker：现有 Bollard 适配器；事件、回读、流式请求，能力协商；按实测引入受控会话复用。
5. operlith-infra-container-registry：保留独立 Registry 服务，不混淆 Registry 与 Engine 授权。
6. Compose 执行器：明确 CLI 版本与目标上下文；结构化参数、明确目录；有限日志和退出状态；禁止隐式切换目标。
7. 共享基础设施：redb 仅保存配置、有限历史和用户偏好；凭据使用既有密钥与存储方案。运行状态始终由引擎提供。

状态同步：订阅先行 → 获取快照 → 缓冲失效事件 → 回读受影响对象 → 发布不可变增量 → 周期校准。若失效或溢出，标为 stale 后重建，不能用时间戳判断绝对因果顺序。

任务状态：Queued → Running → Succeeded/Failed/CancelledLocal/UnknownOutcome；后者只读核对后更新。每次写操作记录目标、意图、确认、回读结果。UI 生命周期与后台任务生命周期分离。

## 6. 阶段计划与验收标准

阶段是专项建议编号，须结合仓库既有 CMT 计划评审。每阶段独立验证，需有 CI 通过和真实运行证据。未满足验收条件时不得声称完成。

- C0 基线与证据：本轮完成固定提交、69 个文件来源清单、主要调用链和 8 项独立模型测试。待补源码全量本地 checkout、Rust 单测、隔离 Docker、平台预览与 CI 记录，完整验收尚未通过。
- C1 可靠连接与读模型：复用连接和分区请求 generation，端点切换无跨环境写入。引擎适配约定、错误、取消、响应限制和分页都用真实引擎验证，100 次上下文切换无过期结果污染。
- C2 事件流与日志指标：实现 reconciliation 和断线恢复；真实引擎下进行资源增删、重启、事件断线、慢消费者及取消。建议初始可核验目标：2 万条合成日志在消费者能够持续处理时顺序送达；队列不越配置；UI 允许有证据的淘汰；非真实引擎模型不能替代。
- C3 核心生命周期：容器启动/停止/重启/删除与镜像操作 UI，强化回读及 UnknownOutcome。真实隔离资源测试只读策略、误目标拒绝、确认取消和未知结果恢复。每类操作分别验证成功、失败、取消、超时。
- C4 Compose：项目发现、配置来源、预览、服务依赖、健康状态、生命周期与日志。真实 Compose CLI 用合成项目验证配置无效、依赖启动、部分失败、重复操作、配置缺失、远端仅观察。不可自动删除数据卷。
- C5 多端点及 Podman：验证 Docker 本地、授权 SSH/TLS 远程、Podman 兼容 API；平台能力矩阵一一确认，缺失能力显式禁用。生产默认只读。Registry 与 Engine 使用独立凭据。
- C6 跨工具协同：数据库/API/Git/SSH/消息系统关联草稿；端点身份、端口、配置来源与人工授权一致；不得自动读取明文凭据或建立未授权连接。
- C7 效能打磨：基于同一机器、同一引擎、固定负载测量 CPU/RSS、首屏延迟、更新批次、任务退出、长运行稳定性。分开引擎、GUI、网络开销。运行环境管理单独评估，不作本阶段目标。

## 7. 本轮独立实验

用 Python 3.12 标准库，在隔离环境中实际执行 experiment.py。8 项通过。无外部访问、无 Docker、无生产数据。
- 有界队列：20,000 条顺序接收，队列峰值 128。
- 背压中取消：阻塞生产者被取消，原队列内容不变。
- 字节与行数窗口：40,000 条固定种子合成输入，最终 2,097,141 bytes、2,023 行、淘汰 37,977 行，满足 2 MiB 与 5,000 行边界。
- 过期 generation：旧结果拒绝。
- 事件重排、重复及恢复：600 轮固定种子的源状态回读模型一致。
- UTF-8 跨帧：独立解码产生替换字符，增量解码正确。仅证明机制，不证明实际 Bollard 帧存在该情况。
- Compose 配置来源策略：未知配置、不匹配端点、只读配置拒绝写操作。
- 写操作未知结果：模拟确认丢失，保留 unknown 后只读核对。
注意：Python 的 asyncio 调度不等同于 Tokio/smol。事件实验未采用真实 Docker 事件流；权限模型未验证真实权限边界。无性能基准结论。

## 8. 仓库原生测试与 CI

- 审阅现有 app follow/stats 测试、domain 测试、Registry auth_manifest/pagination 测试、GPUI 视图各类测试，以及驱动内测试。
- crates/operlith-infra-container-docker/src/lib.rs:2191–2249 有需要真实本机 Docker 的显式 ignored 测试。必须在隔离引擎中执行，不能直接使用生产 socket。普通 cargo test-all 不执行 ignored 测试。
- .cargo/config.toml:15–18 定义 fmt-check、clippy-all、test-all；.github/workflows/desktop-ci.yml:135–148,285–290 三平台 gate。固定提交 push workflow 查询返回空列表，不能判定 CI 通过或失败；也不能推断整个仓库没有 CI 历史。
- 补验时使用仓库规定工具链和锁文件，执行 fmt-check、clippy-all、test-all，并定位真实引擎 ignored 测试。在 macOS、Windows、Linux 记录原生窗口、输入、日志、任务退出、端点连接；生成固定提交、命令、退出码、日志和清理证据。未经批准不修改任何远程分支。

## 9. 风险优先顺序

高：跨端点状态错配、未知写操作结果、任务回收未被验证、服务端授权边界、真实运行验收缺失。
中：日志显示队列字节预算、UTF-8 分片、响应全量内存开销、分页可达性、指标语义。
低或后续：Podman 原生支持、跨工具联动、运行环境管理。用户未要求复制其他 GUI、重写引擎或扩展到集群管理。

## 10. 验收及交接

静态证据、对照研究和独立实验可以交付评审；C0 完整验收仍未完成。本报告不声称所有缺陷已复现，也未提出自动写入生产环境。下一步需在具有真实隔离容器引擎和 Rust 工具链的环境补验。原证据包包含固定提交清单、测试源、原始日志和 SHA-256。源文件可通过清单的固定提交链接重新读取。
