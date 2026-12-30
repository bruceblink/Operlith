# 容器工作台分阶段验收记录

本记录配合[容器工作台设计](../../11-container-workbench-design.md)和[交互规格](../../12-container-interactions.md)。主线进度见[开发计划](../../01-development-plan.md)。每次验收记录候选提交、工作树、环境、命令、结果与未执行项。局部测试不能代替其他平台、CI 或真实服务验收。

## C1 可靠连接和读取

### 连接状态与空结果

候选为 `dfacd0cfc27eb1e2c22d048f75969498302eabff`。本地验收通过。修复首次连接失败、旧列表过期和手动恢复时的状态显示，并检查权限变化后的日志和导出行为。

| 验证 | 结果与边界 |
| --- | --- |
| 格式、源码大小、日志检查、编译检查、Clippy、Debug 构建 | 通过。容器工具 66 项通过，工作区 3,266 项通过、45 项忽略。 |
| macOS ARM64 原生窗口 | Debug 使用隔离数据目录，单个浅色窗口。只读适配器连接 Docker Engine 29.10.1。首次断开显示失败，连接后读取一行。停止适配器后旧列表标记过期并显示最后成功时间。手动重试恢复。 |
| 合成响应 | 分别核对 HTTP 504、403、401、200 空结果和筛选无匹配。权限不足与连接失败分开处理。 |
| 日志权限与导出失效 | 回归测试通过。系统保存对话框未核对。 |

实窗和日志记录位于本地 `target/c1-acceptance/5372d56d.O0Jalc/status/`。跨平台和 CI 未验证。该提交未处理列表网络映射。

### 列表网络映射

基线为 `dfacd0cf`，网络映射候选为 `ff8106ac4150f790b19f22fbe0999d1c503b1b59`。最终候选已通过本地复跑，复跑前后源码散列一致。网络映射回退时保留已验收的连接状态修复。

| 验证 | 结果与边界 |
| --- | --- |
| 红灯与回归 | 网络回归先出现 2 项失败。覆盖多网络详情附件、异常格式、兼容输入以及先排序后分页。不能据此认定 Bollard 对任意错误响应都能容错。 |
| 真实隔离引擎 | Docker 29.10.1，linux/arm64，`alpine:3.20`。只读适配器限定 Compose 项目 `operlith-c0-5372d56d` 的 `api`，容器 ID 前缀 `98f247ecec1f`，无暴露端口。实际查询 `/containers/json` 与 inspect，定向实测 1 项通过。 |
| macOS ARM64 实窗 | Debug 浅色单窗口。辅助功能接口读取列表完整名称，详情文字通过截图读取，网络 `operlith-c0-5372d56d_default` 一致。按 `5372d56d_default` 筛选命中同一行。末列可能需要横向滚动，详情可读全名。 |
| 合成实窗 | 四种容器数据升序为「无网络」、`cedar` 和 `quartz`、`daisy`、「未知」。降序为 `daisy`、`cedar` 和 `quartz`、「无网络」、「未知」。请求记录显示列表和升降序没有逐行请求详情。 |
| 未计入验收 | 额外输入第二个网络名和打开多网络详情时，窗口不可再捕获。多网络详情附件等相关行为仅有回归证据。 |
| 最终候选检查 | `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all`、`cargo build --locked -p operlith-bin --bin operlith` 和 `cargo build --workspace --locked` 通过。 |
| 最终候选测试 | `cargo test-all` 通过 3,273 项、忽略 46 项。容器工具 68 项通过，驱动 22 项通过、4 项忽略。Domain 与 App 容器定向 22 项通过，真实引擎定向 1 项单独通过。定向结果与全工作区测试有重叠。 |

`DockerContainerSummary` 增加 `empty_networks_known`，区分已确认无网络和未知。旧序列化数据可读取。外部直接构造该 Rust 结构体字面量的调用方需要补字段。原 `ContainerListQuery` 保留。

真实引擎测试使用专用只读适配器。本次使用与归档 `docker.sock` 等效的 C1 私有 `engine.sock`。启动步骤见[隔离环境](../2026-12-29-container-c0/lab/README.md)。使用归档步骤时，确认 `RUN_DIR` 为本次专用目录后，执行：

```sh
OPERLITH_TEST_DOCKER_SOCKET="$RUN_DIR/docker.sock" \
  cargo test --locked -p operlith-infra-container-docker --test isolated_network -- --ignored --test-threads=1
```

验证脚本、红绿记录与实窗证据位于本地 `target/c1-acceptance/5372d56d.O0Jalc/network/`、`network-verified/` 和 `network-red.log`。这些目录不随文档发布。最终复跑通过。其他平台和 CI 尚未验收。

### 连接草稿与已采用目标（任务 02）

基线为 `b778c1f3` 加任务 02 变更。任务 02 已在 [343e05b5](https://github.com/bruceblink/Operlith/commit/343e05b56725828d946ede71a7c0b01ccc1d668b) 通过本地验收。任务范围见[主计划节点表](../../01-development-plan.md#任务节点表)。C1 的其他任务和跨平台验收仍按各自证据记录。

- Engine 与 Registry 分别编辑、测试和采用配置。测试成功前，资源请求继续使用各自已采用的目标。测试失败或修改草稿后，不得沿用旧的验证结果。
- 采用 Engine 后重新读取该目标。采用 Registry 后重新读取对应仓库和标签。任一草稿失败时，保留另一服务和原目标的有效数据。
- 核对生产只读设置不因改地址而放宽。Registry 地址或 HTTP 设置变化时，不将旧目标的凭据引用带到新目标。
- 切换、关闭或退出时核对旧测试结果不再更新当前界面。底层客户端复用和任务退出时间由任务 05 单独验证。回退本项时保留已验收的连接状态、网络映射和只读限制。

#### 隔离环境

先阅读[隔离环境步骤](../2026-12-29-container-c0/lab/README.md)。核对 Docker Desktop 本机连接、镜像及固定 Compose 项目的归属。发现已有同名资源时停止。沿用该文档的 Compose 启动和合成 Registry 清单准备步骤。本次使用下列专用目录，替代文档中另建目录的步骤。

```zsh
RUN_DIR=$(mktemp -d "${TMPDIR:-/tmp}/operlith-c1.XXXXXX") || exit 1
RUN_DIR=$(cd "$RUN_DIR" && pwd -P) || exit 1
mkdir "$RUN_DIR/registry" || exit 1
```

将文档中的 `LAB_DIR` 指向仓库内的 C0 实验目录。启动 `api` 和 `registry` 后核对健康状态。按文档取得回环 `REGISTRY_ENDPOINT`，再准备合成清单。清单仅写入本次 Registry。

在两个独立终端分别设置相同的 `LAB_DIR` 和 `RUN_DIR`，前台启动只读代理。

```zsh
python3 "$LAB_DIR/readonly_socket.py" "$RUN_DIR/engine.sock"
```

```zsh
python3 "$LAB_DIR/readonly_socket.py" "$RUN_DIR/engine-b.sock"
```

核对两个 socket 位于本次私有目录，`missing.sock` 不存在。两个地址访问同一个受限测试引擎，只验证配置身份和采用流程，不代表多主机验收。

在保存 `RUN_DIR` 和 `REGISTRY_ENDPOINT` 的终端进入仓库根目录，运行[显式启用的连接测试](../../../crates/operlith-tool-container/src/view_live_connection_tests.rs)。

```zsh
DOCKER_HOST="unix://$RUN_DIR/engine.sock" \
  OPERLITH_TEST_REGISTRY_ENDPOINT="$REGISTRY_ENDPOINT" \
  cargo test --locked -p operlith-tool-container --lib \
  real_services_preserve_adopted_targets_after_draft_failure -- --ignored --test-threads=1
```

该测试在 1008×672、1024×768、1440×900 使用 GPUI 离屏窗口和真实隔离服务。离屏检查不证明物理输入、输入法、辅助技术或正式入口的原生窗口行为。原生验收须在隔离桌面按平台另行记录。

完成后核对容器与 Registry 的项目归属。仅在确认属于本次测试后，在两个代理终端按 Ctrl+C 停止本次代理。按隔离环境文档核对并清理本次 Compose 项目。检查专用目录只剩本次创建的文件，再清理这些文件和目录。出现未知资源时停止清理并核对归属。

#### 本轮验收

macOS ARM64 的 Debug 原生窗口使用浅色主题，内容尺寸为 1440×890。通过辅助功能接口执行语义点击。将 Engine 草稿改为 `missing.sock` 后测试失败，采用按钮禁用。刷新仍从原 `engine.sock` 读取列表。

测试 `engine-b.sock` 成功后，未采用时仍显示原列表。点击采用后，旧选择消失，界面返回概览。重新打开容器分区后加载一条记录。两个 socket 指向同一受限 Docker 服务，此结果只覆盖接入点切换。

Registry 的真实服务接入、不可用草稿和恢复读取由 GPUI 离屏测试核对。后续在容器源码等同 `343e05b5` 的 `b1a8528d` 上复核 macOS ARM64 正式 Debug 入口。浅色窗口尺寸为 1440×890，使用辅助功能接口点击。对专属回环 HTTP Registry 测试成功后，显式采用并读取 `operlith/c0`。改用回环端口 0 测试失败，采用按钮禁用。原已采用仓库仍可查询，并回读 `stable`。该结果只覆盖隔离 Registry 的此条原生路径。

| 验证 | 实际结果 |
| --- | --- |
| 工具链和全仓检查 | Rust 1.100.1。运行 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all` 和 `cargo build --workspace --locked`，均通过。 |
| 全工作区测试 | `cargo test-all` 通过 3,286 项，0 项失败，47 项忽略。 |
| 容器工具与驱动 | 容器工具 81 项通过、1 项忽略。驱动 22 项通过、4 项忽略。领域与应用层容器相关测试 22 项通过。 |
| 显式隔离测试 | 网络映射 1 项、Registry 2 项、真实服务草稿 GPUI 离屏 1 项通过。定向测试与全工作区测试有重叠。 |

构建出现 `block v0.1.6` 的 Rust 未来兼容警告及 Debug 链接器的 `__eh_frame` 压缩展开表大小提示。构建退出码为 0。验收日志位于本地 `target/c1-acceptance/5372d56d.O0Jalc/drafts-final/`，不随文档发布。Windows、Linux 原生窗口及 CI 结果未由本轮 macOS 证据覆盖。

### 列表与详情请求归属（任务 03）

主工作区基线为 `f55943bc`。使用已验证的 `b1a8528d` 容器代码和 C0 范围内的只读代理。代理先按原规则核验读取，仅将成功的 `GET /containers/<完整ID>/json` 响应延迟 4 秒。其他请求保持正常，代理权限不变。临时延迟脚本不纳入仓库。

在隔离窗口点击容器行后立即刷新列表。列表约 11 ms 返回 200，详情约 4.013 秒后返回 200，但窗口未打开详情。对照操作不刷新列表，详情约 4.017 秒后返回并正常打开。03 的复现日志位于本地 `target/c1-acceptance/5372d56d.O0Jalc/requests/`。`drafts-reviewed/` 保存 02 的 Registry 原生复核证据。上述目录不随文档发布。

#### 首轮候选

在同一受限 Engine 上重复点击容器行后立即刷新。列表约 10 ms 返回 200，详情约 4.016 秒后返回 200。窗口显示正确的容器 ID 和网络。对 C0 本地真实 Registry 的标签响应延迟 4 秒，刷新仓库后，迟到的 `stable` 标签仍显示。

模拟标签请求返回 403 时，仓库保留，标签清空。返回 401 时，仓库和标签均清空，Engine 仍可读取该容器。首轮候选在失败后仍显示「尚未查询」或「尚未读取 Tag」，后续候选修正了失败状态提示。

请求归属测试覆盖 100 次 A/B 切换后逆序释放、交叉读取、401/403、旧日志流和导出。相同实现的 100 次切换测试另复跑 5 轮。导出仅核对对话框返回后、提交后台写入前的归属及迟到反馈。真实系统保存对话框、已交给后台队列的文件写入及中途撤销尚未验证，任务 07 继续核对。

#### 最终本地验收

修正提示后的候选通过 18 项请求归属回归。容器工具测试 101 项通过、1 项忽略，包含独立仓库和标签的未采用引导、加载中、空结果、空结果后超时及 401/403 摘要。真实隔离服务 GPUI 测试 1 项、Registry 2 项、网络 1 项通过。

`cargo test-all` 通过 3,307 项，0 项失败，47 项忽略。`cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all` 和 `cargo build --workspace --locked` 均通过。定向测试与全工作区测试有重叠。最终复验日志位于本地 `target/c1-acceptance/5372d56d.O0Jalc/requests-final/`，首轮位于同一目录下的 `requests/`，均不随文档发布。

修正提示后的 Registry 文案仅由 GPUI 和真实服务离屏测试复核。首轮原生窗口结果不覆盖修正后的文案。实窗鼠标和系统保存对话框尚未完整验收。任务 03 已在 [ee3a4af9](https://github.com/bruceblink/Operlith/commit/ee3a4af93249fded18c61d9c51b7c0fa4b18e5dd) 完成本地请求隔离验收。回退本项时保留 02 的已采用目标分离、01 的网络映射和断线保护。

### 分页、排序与扫描范围（任务 04）

任务 04 已通过本地专项验收。四类资源使用独立排序列。驱动在已扫描范围内先筛选、排序，再分页。相同排序值用资源标识稳定排序。旧驱动未报告扫描范围时，界面显示范围未知。分页总数只表示已扫描范围内的匹配数。筛选或排序变化后回到有效页。

#### 真实引擎只读复核

本机 Docker Desktop 上的 Docker Engine 29.10.1 提供一个隔离容器。通过 `list_containers_page` 按网络筛选，核对超出页码回落到有效页，并报告完整扫描。该测试只覆盖单容器真实引擎，未验证真实大集群或多主机。

#### 合成服务与离屏复核

专用 Unix socket 服务为容器、镜像、网络和数据卷各提供 101 项倒序数据。测试数据包含同值排序、已知空网络和缺失网络。GPUI 使用 TestPlatform 和 Metal 离屏渲染，在 1008×672、1024×768、1440×900 的明暗主题下核对 100/1 翻页。容器按名称排序后回到第一页。镜像、网络和数据卷分别翻到第二页，再返回第一页。

空列表和每类 3 项均通过 HTTP 响应核对。离屏只核对容器的空列表和 3 项。网络 513 项、容器 20,001 项时，唯一匹配项位于扫描范围之外。界面显示范围内无匹配和结果可能不完整。清除筛选后恢复第一页 100 项，仍显示截断提示。回归测试检查筛选按钮不因清除入口出现而位移。最小宽度另核对长提示和布局。

扫描上限约束后续映射和匹配范围。Bollard 已先反序列化响应，不能据此保证反序列化前的传输或内存上限。Bollard 的网络列表模型不提供容器数，网络摘要无法区分未提供与真实零值。离屏结果不证明物理鼠标、输入法或系统辅助技术行为。

回退时须协调域、应用、驱动和界面的分页接口变更，保留 00 至 03 的断线保护、网络映射、已采用目标和请求隔离。回退后复核旧列表读取和排序行为。

#### 审核候选与检查

候选基于 `f1e92cbb`，包含 28 个分页源文件和测试文件。排除两份进度文档后的 Git tree 为 `eaf897b99fb5232927b818d9374576063bfa78c1`。使用 Rust stable 1.101.0。

`cargo build --workspace --locked`、`cargo fmt-check`、`make size-check log-check`、`cargo check-all` 和 `cargo clippy-all` 通过。容器工具测试 112 项通过、1 项忽略。Docker 驱动测试 39 项通过、4 项忽略。领域与应用层容器筛选测试 27 项通过。显式启用的真实环境测试 4 项通过。

`cargo test-all` 共 119 组，3,340 项通过，0 项失败，47 项忽略。定向测试与全工作区测试有重叠，不相加。验证前后 1,734 个源码文件摘要一致。

离屏验收生成 43 张图。只读观察方法仅用于隔离归档，主工作区未加入该方法或临时接入代码。

### 客户端复用与退出（任务 05）

首次 Engine 专项验收时，Registry 取消后仍可能请求下一页，挂起连接未在 5 秒内关闭。当时任务 05 和 C1 尚未完成验收。后续 Registry 修复已通过本机专项验收。

主工作区候选基于 `5162cc42`，包含 15 个代码文件。排除两份进度文档后的 Git tree 为 `da54a648f508b7e69a2ce178ac634908164cf148`。环境为 macOS ARM64、Rust stable 1.101.0。

#### Engine 读取与退出

修复前的 `5162cc42` 在同一视图重复读取时重复协商。该版本切换端点或释放视图后，旧列表和详情仍可能占用连接。回归核对会话隔离、取消和实际退出。前四个请求仍挂起时，第五个请求排队。此时取消后，第五个请求未发往服务端。GPUI 退出回调总预算为 200 ms，等待 Engine 关闭使用 120 ms。视图释放和切换在后台等待至多 10 秒，不抢焦点。旧驱动未选择会话时保持原行为。

`DockerDriver` 现在是带状态的 `Clone` 类型。调用点使用 `new()` 或 `default()`，不再使用 `Copy` 或常量构造。会话复用已协商客户端。现有证据不保证 TCP socket 连接池复用。

#### Release 配对测量

两次测量使用独立 Release 目标，期间无其他编译负载。每轮重启探针进程，轮次内复用同一驱动和配置，连续读取 `list_containers_page`，页码 1、每页 500。基线和候选各 5 轮。首测每轮 24 次，反向复测每轮 40 次。下表为五轮 P50 和 P95 各自的中位数，单位为微秒。

| 测量 | 端点 | 基线 P50 / P95 | 候选 P50 / P95 |
| --- | --- | --- | --- |
| 首测 | 本机只读 Engine | 7,490 / 9,873 | 4,190 / 5,341 |
| 反向复测 | 本机只读 Engine | 6,903 / 8,811 | 4,376 / 7,235 |
| 首测 | 合成 101 项 | 848 / 1,020 | 732 / 1,129 |
| 反向复测 | 合成 101 项 | 800 / 878 | 664 / 772 |

本机 Engine 仅通过只读代理读取一个容器，未统计其握手次数。合成服务每轮核对 `/version` 次数。基线为 24 或 40 次，候选为 1 次。首测合成 P95 上升，反向复测未复现。

另做原始列表对照。两路均只协商一次。短运行时每次新建 Tokio current-thread 运行时，复用运行时使用单个运行时。下表为每次对照的成功样本 P50 / P95，单位为微秒。两路不含领域映射。

| 测量 | 端点 | 短运行时 | 复用运行时 |
| --- | --- | --- | --- |
| 第一次 | 本机只读 Engine | 3,905 / 5,419 | 4,790 / 6,638 |
| 反向测量 | 本机只读 Engine | 5,132 / 9,400 | 4,039 / 5,179 |
| 第一次 | 合成 101 项 | 511 / 599 | 507 / 695 |
| 反向测量 | 合成 101 项 | 505 / 577 | 493 / 571 |

单独测运行时创建与复用可见差异。原始列表对照的收益随测量顺序变化，尚不支持常驻运行时。当前采用短运行时，复用会话客户端。

#### 检查与复验

主工作区 1,741 个源码文件的验证前后摘要一致。`cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all` 和 `cargo build --workspace --locked` 均通过。容器工具测试 117 项通过、2 项忽略。Docker 驱动 51 项通过、4 项忽略。容器域与应用测试 31 项通过。显式真实测试 5 项通过，其中 Engine 网络 1 项、GPUI 会话与草稿 2 项、Registry 2 项。

12 个生命周期测试独立运行 10 轮通过。取消普通读取最长 214 µs，测试保留了故意挂起的独立草稿。关闭握手最长 115 µs，取消含排队读取最长 117 µs。日志和指标握手最长分别为 27,194 µs、27,188 µs。数据见本地 `idle-life-results.json`。

一轮全仓测试与另一轮运行时间重叠。系统监控测试 `confirmed_action_ends_only_the_selected_owned_process` 失败，未输出具体断言。同一测试二进制单独复跑 5 次通过。失败原因尚未确定。随后单独运行 `cargo test-all`，120 组共 3,361 项通过、0 项失败、48 项忽略，包含原先失败的用例。若容器会话回归可重复，协调回退域、应用、驱动和视图的会话变更，保留此前的断线保护、目标隔离和分页行为。

#### Registry 修复前未完成项

修复前的自建回环 HTTP 实验在首个 catalog 请求到达后丢弃 future。放行含下一页链接的响应后，驱动仍请求第二页。挂起响应时，原请求超时和连接关闭约为 8 秒。两项取消回归未通过。验收条件是关闭视图后不再翻页，挂起连接在 5 秒内关闭，同时保留正常请求的 8 秒超时、分页和凭据规则。

#### Registry 修复与本地专项验收

Engine 已在 [3041f827](https://github.com/bruceblink/Operlith/commit/3041f827b6c21b625ffc0cea0f94b181e3e88e10) 推送。Registry 候选包含 22 个代码、测试和清单文件。排除两份进度文档后的 Git tree 为 `c845d6bd7eea49991b55491ff49af30fda34047c`。任务 05 和 C1 已通过本机专项验收。

每个视图创建独立 Registry 会话。切换配置关闭旧会话，离开分区取消普通读取，草稿测试使用独立作用域。退出时 Engine 和 Registry 同步发出关闭信号，共用 120 ms 等待预算。请求归属检查继续拒绝旧结果。

受控回环 HTTP 中，首个 catalog 响应放行后，已取消请求不再读取下一页。正常挂起请求在 8003 ms 返回超时，服务端在 7996 ms 观察到关闭。主动丢弃挂起请求复测 5 轮，服务端检测 EOF 或 Reset 最长 140 µs，随后观察 pending 归零最长 214 µs。受控测试另核对截断、分页、Link 同源、4 路普通读取与独立草稿、16 MiB 响应限制及跨视图取消。

真实 `registry:2` 仅使用本机回环合成仓库。GPUI 离屏中关闭 A 后，B 仍可刷新并读取 `stable`。显式真实隔离服务 6 项通过，其中 Engine 网络 1 项、Registry 2 项、GPUI 会话与草稿 3 项。该结果不覆盖远端凭据、跨平台、物理输入或全量发布。

Rust stable 1.101.0 下，1,750 个源码文件的验证前后摘要一致。`cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all` 和 `cargo build --workspace --locked` 均通过。`cargo test-all` 共 122 组，3,378 项通过、0 项失败、49 项忽略。Registry 定向 16 项通过、2 项忽略，Docker 驱动 51 项通过、4 项忽略，容器域与应用 34 项通过，容器工具 123 项通过、3 项忽略。定向测试与全仓测试有重叠，不相加。

回退只涉及本次 Registry 会话和共用退出等待。保留 Engine 会话、03 请求归属及此前分页行为。

## C2 事件、日志和指标

### 历史与持续日志 UTF-8（任务 06）

基线为 [1d27441f](https://github.com/bruceblink/Operlith/commit/1d27441f4d6c66b943ea41ad213571bbbbb7e0a7)。排除两份进度文档后的 23 个代码和测试文件对应 Git tree `0914f05af1ef3031b2a4b9cb1fb35466a320c8cf`。本次验证使用 macOS ARM64、Rust stable 1.101.0 和 Docker Desktop `desktop-linux`。Engine 为 29.10.1，运行在 linux/arm64。两轮主仓候选仅有应用测试导入的格式差异，驱动探针二进制相同。

复用[日志实验说明](../2026-12-29-container-c0/lab/stream-test.md)、[服务配置](../2026-12-29-container-c0/lab/stream.yaml)和[探针](../2026-12-29-container-c0/lab/log_probe.rs)。Docker 日志驱动为 `local`，镜像为 `alpine:3.20`。测试服务无网络和端口，重启策略为 `unless-stopped`。每轮重新创建服务，核对容器身份并清理。

#### 实际日志实验

基线将「中」拆到两个帧后分别解码。跟随结果为 16,403 字节，含 3 个替换字符。历史 `tail=1` 读取错误。Engine 原始 `tail=1` 仅返回含换行的 14 字节尾段，`tail=2` 返回 16,384 和 14 字节。

两轮独立重建服务的候选实验均按顺序读到 20,000 行。探针完成两次背压重试，末行 16,397 字节且无替换字符。历史 `tail=1` 和 `tail=4` 正确。持续背压重试 6 次后取消成功，探针退出码为 0。

每轮另用本地只读探针检查 `tail=1/4/200`，分别开启和关闭时间戳，共 6 组通过。开启时间戳时，每个完整逻辑行仅有一个时间戳，无额外警告。CLI 对照共 20,001 行。

#### 处理边界

驱动按日志流组装完整行。正常结束时保留尾行，异常或取消时不发送未完成的半行。非法 UTF-8 使用替换字符并提示。超过 2 MiB 的整行丢弃并提示。为找回跨帧前缀，历史读取在 Engine 的 `tail` 请求数上最多增加 129。发送给 Engine 的 `tail` 不超过 5,000。该设置依据本机 16 KiB 帧实验，不能保证取回 Engine 未返回的前缀。

实际 Engine 实验覆盖跨帧和历史尾段。非法字节、超长行、缺失前缀及异常结束的边界另由合成测试验证。界面警告独立于日志正文、复制和导出。旧请求和失权读取不保留旧警告。

#### 检查与离屏验收

主仓 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all` 和 `cargo build --workspace --locked` 均通过。Docker 驱动 65 项通过、0 项失败、4 项忽略。Registry 16 项通过、0 项失败、2 项忽略。容器域与应用 36 项通过，容器工具 129 项通过、3 项忽略。`cargo test-all` 共 122 组，3,400 项通过、0 项失败、49 项忽略。定向测试与全工作区测试有重叠，不相加。

显式真实隔离测试 6 项通过。其中网络 1 项、GPUI 视图与真实 Engine 和 Registry 会话及草稿 3 项、Registry 标签与清单 2 项。该结果不覆盖其他平台、远端凭据或发布验收。

GPUI Metal 离屏合成验收覆盖 360×672、800×672、1024×768、1440×900 四种尺寸，分别使用明暗主题。每种组合验证正常、前缀、无效字节、尾行、超长和组合场景。流程从列表进入详情和日志，再持续、暂停、停止。历史与停止后共生成 96 张图。Vision 本机文字与位置检查通过，精确边界由 `VisualTestContext` 断言。未验证物理输入。

本项不验收日志队列预算、完整退出或全部脱敏。验收 06 时，界面主动停止误报「采集失败」的问题留到任务 07。回退本项时协调回退日志组装、警告接口及界面提示，保留任务 00 至 05 的连接、请求隔离、分页和会话行为。

### 持续日志队列与退出（任务 07 第一项）

基线为 [b01c83a6](https://github.com/bruceblink/Operlith/commit/b01c83a6845e5b7502f8e517eae2d36eb1293791)。排除两份进度文档后，11 个代码和测试文件对应 Git tree `2f401b7eaf7d0d0cc3ac94a905646c1d256bf46d`。本项已通过本机专项验收。脱敏和窗口预算见下一项，复制和导出仍待验收。

#### 回归与处理方式

修复前 UI 定向测试 5 项中 3 项失败。视图释放后旧入口仍可接收日志，暂停后停止没有丢弃提示，接收入口只限制条数。正常结束与权限拒绝的基础测试通过。

队列同时限制 128 条和 2 MiB 正文字节。首行启动批处理，最多等待 100 ms。达到 32 条或 512 KiB 时提前处理。正常结束先显示队列和暂停窗口中的尾部数据，再提示结束。主动停止和取消显示中性提示。丢弃待显示行时显示已知数量。权限拒绝清除对应日志和提示，旧请求不能更新新视图。

20,000 行慢消费者测试连续 10 轮保持顺序。独立字节测试达到 2 MiB 后验证背压。历史日志首次读取取消和保留旧日志时取消的界面选择器均单独验证。关闭后旧入口立即拒绝写入。

#### 真实引擎与离屏检查

本机 macOS ARM64、Rust stable 1.101.0、Docker Desktop `desktop-linux` 使用 C0 专属 `alpine:3.20` 服务。日志驱动为 `local`。两轮均重新创建并清理服务。GPUI 测试平台每轮读取 20,001 行，保留末 5,000 行，淘汰 15,001 行。保留正文 61,388 字节，替换字符数为 0，末行完整。

| 轮次 | 队列峰值 | 关闭与释放 |
| --- | --- | --- |
| 1 | 128 条、16,685 字节 | 待读取数从 1 到 0，队列释放，等待 22 ms。 |
| 2 | 128 条、17,081 字节 | 待读取数从 1 到 0，队列释放，等待 21 ms。 |

关闭等待是本次测试结果，不作为性能基准。此测试使用 GPUI 离屏平台，不代表原生窗口或物理输入验收。沿用 06 的 48 种场景，重新生成历史与停止后的 96 张图。历史日志的 48 张图与 06 的哈希一致，停止后的 48 张图未出现「采集失败」。Vision 文字与位置检查通过。

主仓 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all` 和 `cargo build --workspace --locked` 通过。Docker 驱动 65/0/4、Registry 16/0/2、容器域与应用 36/0/0、容器工具 146/0/4，数字依次为通过、失败和忽略。`cargo test-all` 共 122 组，3,417 项通过、0 项失败、50 项忽略。定向测试与全仓测试不相加。06 的 6 项本机真实测试通过。新增 GPUI C0 真实测试独立运行两轮通过。

#### 复现实验

先在仓库根目录执行合成回归。每轮失败时停止并保留输出。

```zsh
rustup run stable rustc -Vv
(
  for round in {1..10}; do
    cargo +stable test --locked -p operlith-tool-container --lib \
      view::log_queue::tests::a_slow_consumer_receives_twenty_thousand_lines_in_order \
      -- --exact --test-threads=1 || exit 1
  done
)
```

真实测试按[准备专用服务](../2026-12-29-container-c0/lab/stream-test.md#准备专用服务)操作。仅使用 macOS 本机 Docker Desktop 的 `desktop-linux` 和固定本地 socket。确认无同名容器、网络或卷，镜像已存在，再启动专属服务。任一检查失败时停止。每轮新建服务，不复用已触发的容器。

核对本次完整 ID、容器名称、项目、服务和测试标签。确认日志驱动为 `local`。在同一终端回到仓库根目录，保留准备步骤中的 `STREAM_ID`。下方视图测试使用此 ID，无需编译 C0 探针。

```zsh
cd "$REPO_DIR" || exit 1
[[ ${#STREAM_ID} -eq 64 && "$STREAM_ID" != *[!0-9a-f]* ]] || exit 1
[[ "$(docker context inspect desktop-linux --format '{{.Endpoints.docker.Host}}')" == "unix://$HOME/.docker/run/docker.sock" ]] || exit 1
CURRENT=$(docker --context desktop-linux compose -f "$LAB_DIR/stream.yaml" ps -q stream)
[[ -n "$CURRENT" ]] || exit 1
CURRENT=$(docker --context desktop-linux inspect --format '{{.Id}}' "$CURRENT")
[[ "$CURRENT" == "$STREAM_ID" ]] || exit 1
IDENTITY=$(docker --context desktop-linux inspect --format '{{.Name}} {{index .Config.Labels "com.docker.compose.project"}} {{index .Config.Labels "com.docker.compose.service"}} {{index .Config.Labels "operlith.c0.fixture"}}' "$STREAM_ID")
[[ "$IDENTITY" == "/operlith-c0-stream-5372d56d-stream-1 operlith-c0-stream-5372d56d stream stream-5372d56d" ]] || exit 1
[[ "$(docker --context desktop-linux inspect --format '{{.HostConfig.LogConfig.Type}}' "$STREAM_ID")" == local ]] || exit 1
rustup run stable rustc -Vv
OPERLITH_TEST_STREAM_ID="$STREAM_ID" cargo +stable test --locked -p operlith-tool-container --lib view::log_live_tests::reads_c0_stream_and_releases_view_session -- --ignored --exact --nocapture --test-threads=1
```

看到「准备订阅 C0 合成日志」后，在第二终端执行[实验说明](../2026-12-29-container-c0/lab/stream-test.md#启动探针与触发)中核对和触发的命令。核对同一项目、完整 ID 和三个标签。至少等待 3 秒后触发。订阅提示不代表服务端已确认订阅。触发过早时保留失败结果，清理后新建服务复验。

测试退出后，按[清理步骤](../2026-12-29-container-c0/lab/stream-test.md#清理)再次核对身份并仅清理本次项目。核对失败时停止清理。第二轮重新创建服务并核对新 ID。

本项回退只涉及持续日志队列、批量更新和视图退出提示。保留 06 的日志组装、警告和权限处理。

### 脱敏与窗口预算（任务 07 第二项）

基线为 [22859802](https://github.com/bruceblink/Operlith/commit/228598022dce6f43a70ec4e25195f596b68df1d3)。排除两份进度文档后，3 个应用层代码和测试文件对应 Git tree `f35dfd4e06a8c3e9a447eb33889a2be3fd9a3c61`。本机专项验证覆盖历史与持续日志。复制和导出界面仍待验收。

历史与持续读取共用整行脱敏规则。规则仅识别已有敏感标记，无法识别所有秘密。应用层检查平台、查询和取消状态。服务端拒绝时，视图处理权限失效。历史日志在脱敏后重新计算字节数。超出窗口预算时从最旧行开始淘汰，保留最新完整行，并更新丢弃数和截断状态。

先用定向测试复现脱敏后超限，再验证修复。测试覆盖已有标记的大小写、普通行、持续读取的背压重试和取消。定向测试也核对已有丢弃数与新淘汰数的累加。

```zsh
rustup run stable rustc -Vv
cargo +stable test --locked -p operlith-app --lib container_log_warning_tests -- --test-threads=1
```

真实补充实验使用同一份外部临时 Rust 探针和 Compose 覆盖文件。仅访问经完整 ID、名称和三个标签核对的 C0 专属容器。Docker CLI 与驱动均核对原始三行。三行分别为 100、2,097,046 和 6 字节，合计 2,097,152 字节。

基线脱敏后为 3 行、2,097,187 字节，未标记截断，探针失败。修复后保留最新 2 行、2,097,087 字节，淘汰 1 行并标记截断。探针通过，无解码警告。

跨帧合成敏感行的历史与持续读取另经真实 Engine 核对。Docker local 原始输出为 133 帧、4 行，行长为 16、16,408、2,097,168 和 15 字节。历史与持续读取结果均为 3 行，历史共 72 字节。敏感行整体隐藏，超长行整体丢弃，尾段未进入结果。实验只用合成内容，不输出正文。临时探针和覆盖文件不纳入项目。

主仓 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all` 和 `cargo build --workspace --locked` 通过。应用库 390/0/2，容器域与应用 38/0/0，Docker 65/0/4，容器工具 146/0/4，数字依次为通过、失败和忽略。

`cargo test-all` 共 122 组，3,419 项通过、0 项失败、50 项忽略。定向测试与全仓测试有重叠。显式本机 7 项通过，包含 C0 真实 GPUI 的 20,001 行测试，关闭等待 21 ms。回退本项时保留 06 的组行和 07 第一项的队列与退出保护。

### 复制与导出范围（任务 07 第三项）

基线为 [f2c775ca](https://github.com/bruceblink/Operlith/commit/f2c775ca198eecbdf0b5b292285f8c1895e8d607)。排除进度文档后，12 个代码和测试文件对应 Git tree `0c8a5a14588174565ebae2605b1c157ae12cad01`。接续中断的六文件候选，不覆盖本机原工作树。

复制和导出共用打开范围选择时固定的已加载日志快照。用户可选择当前筛选日志或全部已加载日志，预览完整行数、字节数和输出流。待展示队列及远端未读取日志不进入快照。已应用的脱敏规则不是所有秘密的识别保证。2 MiB 输出预算包含 UTF-8 字节、流标签与分隔符；放不下整行时不输出残行或跳过该行。无匹配时禁用该范围。

重新读取、端点或页面切换、读取权限失效时取消原输出请求。确认导出位置后再次核对请求身份；阻塞写入检查取消标记，在写入、临时文件同步完成后的替换前再次检查。拒绝时保留原目标文件并清理本次临时文件。替换完成后不自动回退；最终检查之后出现的状态变化不作为取消已提交文件的证据。持续读取启停不改变固定快照，重新开始持续读取不清零已淘汰窗口计数。

Mac ARM64 Rust 1.101.0 下的定向测试实际核对 GPUI 离屏 360×640 筛选与全部范围复制、待展示日志隔离、已打开范围在权限失效后的拒绝，以及实际临时目录文件字节、替换前取消原文件保持不变和无残留。使用实际输入控件设置筛选。整行容量、空匹配、流标签、后续读取取消和持续窗口计数均有回归测试。未使用系统剪贴板、真实用户文件或生产 Engine。原生保存对话框、三平台实窗及完整尺寸矩阵仍待复验。

`cargo check-all`、`cargo clippy-all`（严格警告为错误）及全仓 `cargo test-all` 实际通过：122 组，3425 项通过、0 项失败、50 项忽略；容器工具 152/0/4。初次筛选复制离屏测试发现测试数据只改视图字段、被输入组件的订阅覆盖，改用实际输入控件后原断言通过。初次严格 Clippy 报告可折叠条件，按提示修复并重新通过。忽略项目和旧原生历史不计本次通过。 正式入口 `cargo build --locked -p operlith-bin --bin operlith` 实际成功；保留既有 Apple linker `__eh_frame` compact unwind 警告及第三方 block 未来兼容提示，不降低警告策略。格式、源码尺寸、日志规范及计划检查器七项测试均通过。

### 资源事件读取与合并提示（任务 08 第一项）

基线为 [fcc33d24](https://github.com/bruceblink/Operlith/commit/fcc33d244e23c55b3e9990876e217d9b8b5faef8)。事件流仍通过现有 Engine 会话与已配置的授权端点读取，不增加写操作。独立单许可避免事件占用普通读取、日志或连接草稿的许可；复用现有会话退出和请求取消机制。

领域接口只交付有界资源 ID 和资源类别，不转发事件动作、属性、时间戳或原始数据。已解码但未支持的类别、缺失或无效 ID 提示全量核对；无法解码的事件返回协议错误，不支持事件的驱动明确返回错误。应用层以四位原子集合合并资源类别，重复或乱序事件不会增长队列。消费时先取走集合，回读期间新提示保留给下一轮。每个订阅必须使用独立集合；停止或丢弃订阅要求再次核对该集合，不更新其他端点的集合。

Bollard 0.21.1 不公开独立响应头确认。因此开始读取不代表订阅已建立；第一次解码事件时再次要求全量回读。流结束返回可重试网络错误，不能当作正常同步完成。本项仅限制应用层提示集合与传出的 ID，不宣称限制 Bollard 对原始事件的接收字节数，也不证明 Engine 无丢失。后续必须由工作台调度定期核对、区分过期与断联、限制重连频率，并按当前端点和请求代次读取快照。现有页面切换会调用 invalidate_requests 取消普通 Engine 读取；接入时必须明确事件订阅的端点生命周期，不能将页面切换误报为 Engine 断联。

Mac ARM64（Rust 1.101.0、Docker Engine 29.10.1）定向真实测试使用唯一命名的专用数据卷。未把任务启动当作订阅成功；实际收到同一数据卷的变更提示和首次全量核对提示。普通列表读取仍可完成，取消空闲订阅后线程退出、待执行读取数归零，并清理专用数据卷。实际执行命令如下：

```sh
cargo test --locked -p operlith-infra-container-docker --lib event_operations::engine_tests::follows_real_volume_event_and_cancels_idle_session -- --ignored --exact --nocapture
```

不停止用户 Docker Engine，不改变真实服务或数据。新增八项确定性测试覆盖非法事件 ID、首次提示、流结束、消费者关闭、重复和乱序合并、回读期间新提示、驱动不支持及丢弃订阅隔离。全仓格式、编译检查、严格 Clippy 和 `cargo test-all` 已通过（122 组，3433 项通过，0 项失败，51 项忽略）；独立明确运行的真实 Engine 测试 1 项通过，不将其混入常规测试总数。正式桌面入口构建、源码尺寸、日志规范与开发计划检查器 7 项测试通过；构建仍保留既有 Apple linker 和第三方 block 兼容性提示。该项不等于 UI 自动刷新、断线自动恢复、权限状态和跨端点原生交互验收通过。

### 概览与列表自动回读（任务 08 第二项）

基线为 [b8ae973b](https://github.com/bruceblink/Operlith/commit/b8ae973b603bbf52ac9213719d8a3dcd104f03ac)。已接入现有容器工作台，不修改依赖、容器操作权限或生产写入接口。

每个已采用的 Docker 端点拥有独立事件集合及读取会话。事件读取与普通页面请求取消分离：选择其他资源页面并不结束当前端点的订阅；切换端点、平台或关闭视图时取消旧订阅并关闭所属会话。应用退出仍在已有总等待预算内发出所有关闭信号。迟到的事件回调必须匹配同一集合身份，迟到的列表回调仍须通过已有请求归属检查。

概览及容器、镜像、网络、数据卷列表每 250 毫秒检查一次失效集合。自动读取只在当前列表未读取时启动，不为每条事件发起请求。实际重新查询成功后才更新快照；读取过程中收到的事件保留给下一批。每 30 秒对当前资源查询重新核对，即使没有新事件；首次资源读取成功不等待事件。日志和 Registry 页面不被此机制自动刷新。当前仅重新读取可见列表或概览，不保证已选详情主动更新。

查询失败保留同一查询可读的旧快照并标为可能过期，失效标记不会因为已经取走而消失。失败后以 1 秒起、逐次倍增、最多 30 秒的等待重新读取；成功重置等待。权限或配置拒绝暂停自动查询，用户可明确手动重试；身份失效仍清除原有受保护数据并停止订阅。事件流结束单独安排有界重连，实际列表查询负责确认端点连接状态，事件流安静不是断联或新鲜度证据。缺少事件能力或事件读取被拒绝时使用定期刷新。界面明确区分事件观察、事件连接恢复和定期刷新，不将事件任务创建视为连接成功。

Mac ARM64、Rust 1.101.0、Docker Engine 29.10.1 的实际专项测试：使用独立命名并加专属标签的测试数据卷，真实事件驱动 GPUI 离屏列表显示新数据卷，在删除它后通过真实事件刷新为空，未等待 30 秒定期核对。测试调用定时检查入口推进回读，不按原生时钟或原生窗口验收；取消事件会话，实际待退出读取数为 0，测试卷已清理。执行：

```sh
DOCKER_HOST=unix:///var/run/docker.sock OPERLITH_TEST_EVENT_DOCKER=1 \
cargo test --locked -p operlith-tool-container --lib view::live_connection_tests::event_refresh_tests::event_refresh_real_engine_volume_reconciliation -- --ignored --exact --nocapture
```

确定性及离屏回归验证：取走失效提示后列表失败、无新事件、不立即重试、有界等待后一次成功回读；端点 A 请求待处理，切换 B 成功，A 的迟到错误及提示不能改写 B 或安排 B 的请求；安静事件、周期核对、重复失败的最大等待、事件流结束时有界重连及不支持时进入定期刷新、权限拒绝后显式重试。保留已有端点、列表、详情、日志、权限和退出测试。首次全包测试暴露旧驱动被多开事件会话的问题；补充了事件能力声明，不支持的驱动只进行定期核对，不创建额外会话；保留原退出断言。新增测试拆分为独立模块，避免现有测试文件超过源码尺寸限制。

最终本机定向容器工具测试 158 项通过、0 项失败、5 项忽略；全仓 `cargo test-all` 122 组、3439 项通过、0 项失败、52 项忽略（新增六项确定性及离屏回归）。独立明确执行真实 Engine 测试 1 项通过，未与常规统计重复。格式、全目标编译、严格 Clippy、正式入口构建、源码尺寸、日志规范及计划检查器 7 项测试通过；保留既有 Apple linker 与第三方 block 兼容性警告。

第二项验收当时未停止用户 Engine，也未操作用户卷。隔离连接断开、自动重连与完整快照重新同步当时仍待执行。第三项记录如下。

### 断连、丢失与恢复（任务 08 第三项）

2026-12-30，基线为 `fabc4d8e`。未计说明文档的候选 Git tree 为 `7c03d7b8bded0ba973c2b3794ba5c5ae8cca8c35`。本项通过本机隔离专项验证。复现步骤见[事件断连与恢复](lab/01-event-recovery.md)。

三项确定性及离屏回归覆盖重连等待、权限恢复后的显式刷新和旧驱动。修复前重连等待为 8 秒，预期为 1 秒。权限恢复后点击刷新时，订阅次数为 1，预期为 2。保留旧驱动不创建额外事件会话的检查。代理的 Python 离线回归 7 项通过。

主仓实测使用 macOS ARM64、Rust 1.101.0、Docker Engine 29.10.1。C0 专属容器使用 Linux ARM64 的 `alpine:3.20`，无端口，网络为 `none`。GPUI 离屏测试按实际经过时间推进检查。代理注入断连、丢事件和事件接口拒绝，资源回读仍访问本机 Engine。未停止用户 Engine。

暂停专属容器后，事件驱动回读用时 479 ms。注入断连后 487 ms 显示过期，未发详情请求。恢复容器运行并切回在线后，自动重连回读用时 675 ms。丢弃一次真实暂停事件后，周期核对在 30.201 秒读到暂停状态。

事件接口返回 403 时仅使用定期核对。恢复后手动刷新用时 36 ms 重新订阅，397 ms 后通过事件回读。关闭用时 62 ms，普通与事件待处理读取数及代理活动流数均为 0。专属容器和私有代理已清理。以上时间仅为本轮观测，不作为性能保证。

主仓 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all` 和 `cargo build --workspace --locked` 通过。全仓 `cargo test-all` 共 122 组，3,442 项通过、0 项失败、53 项忽略。另行明确运行的 7 项真实 Engine 与 Registry 测试及 7 项 Python 测试不计入该总数。构建保留既有 Apple linker `__eh_frame` 和第三方 block 0.1.6 兼容性提示。

本次隔离断连实测覆盖容器列表。已选容器详情的后续验证见第四项。回退时保留前两项的事件失效集合、权限检查和请求归属保护。

### 已选容器详情恢复（任务 08 第四项）

2026-12-30，基线为 `9c2cf0bb`。未计说明文档的候选 Git tree 为 `350d2ab8fa540223af880596d29f87e1c0d4739f`。复现步骤见[事件断连与恢复](lab/01-event-recovery.md)。

基线在暂停事件后等待 15 秒超时。代理记录列表请求 2 次、详情请求 1 次。主仓使用 macOS ARM64、Rust 1.101.0、Docker Engine 29.10.1 和 C0 专属容器。GPUI 测试平台模拟点击，代理注入断连。

暂停后 453 ms 列表与详情均读到 `paused`。断连后 469 ms 禁用过期详情。离线恢复容器运行并切回在线后，729 ms 读到运行中。关闭详情后再次暂停和恢复只刷新列表。代理共记录列表 6 次、详情 3 次。关闭视图后 55 ms 待处理读取和活动流均归零。专属容器和代理已清理。时间仅为本轮观测。

新增 10 项 GPUI 回归覆盖四类资源、局部失败与权限清理、同一目标的滚动与指标保留、在途连续提示合并及晚到回复隔离。保留原主动详情失败清理测试。合成状态的 Metal 离屏样例在 1008×672、1024×768、1440×900 的明暗主题下检查读取中、过期和已恢复状态。18 张图的四个按钮无重叠，中文文字识别核对通过。

列表与详情测试分两轮新建资源，每轮实际运行 1 项并通过。主仓 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all`、`cargo build --workspace --locked` 和 `cargo test-all` 通过。全仓 122 组，3,452 项通过、0 项失败、54 项忽略。另行执行的 8 项真实 Engine 与 Registry 测试和 7 项 Python 测试均通过，不计入全仓总数。构建仍有 Apple ld `__eh_frame` 和 block 0.1.6 兼容性提示。

真实服务验证仅覆盖容器详情。镜像、网络和卷的真实详情、原生窗口与跨平台验收仍待完成。离屏点击和合成图不能证明物理输入或原生布局。

### 单次指标缺失值（任务 09 第一项）

2026-12-30，基线为 `3fdfbbd6`。未计说明文档的候选 Git tree 为 `aa4d3c69511347a24f763ea40ab297979d4729ec`。5 项映射回归在修复前失败，修复后通过。复现步骤见[事件断连与恢复](lab/01-event-recovery.md)。

网络收发分别汇总。任一接口缺少对应计数、没有接口或求和溢出时，该方向显示未知。明确返回的 0 保留。Windows `commitbytes` 不能代替实际内存使用量和上限。继续支持 `privateworkingset`。

上一次 CPU 采样时间明确无效、与当前相同或晚于当前时，CPU 值未知。在线 CPU 数量或增量无效时同样显示未知。旧响应缺少 `preread` 但计数齐全时保留兼容处理。相邻 CPU 样本、过期状态和持续采样仍待验证。

主仓在 C0 无网络的 `alpine:3.20` 专属容器上执行单次指标。GPUI 离屏点击后 25 ms 返回有效采样时间、内存用量、上限和百分比。首个 CPU 样本与无网络的收发量均未知。6 秒内没有追加采样，`stats_requests` 为 1。关闭视图后 30 ms，普通与事件待处理读取和活动事件流均归零。代理和专属容器已清理。Windows 内存行为仅由合成响应验证。主仓 Python 10 项测试通过。时间仅为本轮观测。

列表恢复、已选详情和单次指标分三轮创建资源。每轮实际运行 1 项且 1 项通过，均已清理。另有 6 项外部服务测试通过，合计 9 项。三轮的精确命令见[复现说明](lab/01-event-recovery.md)。

主仓 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all`、`cargo build --workspace --locked` 和 `cargo test-all` 均通过。全仓 122 组，3,457 项通过、0 项失败、55 项忽略。9 项真实服务测试和 10 项 Python 测试独立计数。构建仍有 Apple ld `__eh_frame` 和 block 0.1.6 兼容性提示。

### 后续范围

任务 07 的队列、退出、脱敏和窗口预算已通过本机专项验证，复制与导出通过代码、离屏交互及隔离文件测试。原生界面验收仍独立保留。任务 08 的容器列表和已选容器详情已验证。其他资源真实详情、原生窗口和跨平台验收仍待完成。任务 09 的相邻 CPU 样本、过期状态和持续采样仍待验证。各节点的直接前置和验收条件见[主计划任务节点表](../../01-development-plan.md#任务节点表)。本记录保留候选和实际验收证据。

## C2 事件、日志和指标

验证事件重复、乱序、丢失、断线和缓冲溢出。恢复后与引擎重新查询结果比较。分别检查历史与持续日志的跨帧 UTF-8、缺失前缀、超限行、脱敏和尾部处理。用 20,000 行合成日志验证顺序、背压、取消和队列上限。指标检查样本时间、缺失值和关闭后停止采样。

复用[日志实验](../2026-12-29-container-c0/lab/stream-test.md)。回退时保留现有窗口限制和读取权限检查。

## C3 容器与镜像操作

对启动、停止、重启、删除和镜像操作分别验证预览、取消、成功、拒绝、超时与回读。只在专属资源上写入。请求发出后结果不明时先只读核对，不自动重试。回退时保留只读保护和已有查询。

## C4 Compose 工作台

验证配置来源、目标端点、CLI 版本、服务依赖、部分失败和日志。无 CLI 时仅在引擎支持的范围内观察。配置变化后重新预览。回退时保留资源只读观察，不自动删除数据卷。

## C5 多端点与 Podman

分别验证本地、授权 SSH、TLS 和 Podman 的实际能力。缺失能力明确禁用。核对端点隔离、生产只读和 Registry 独立连接。回退时保留 Docker 现有连接方式。

## C6 跨工具协同

核对关联草稿的来源端点、地址、端口、修改和取消。保存不自动连接或读取明文凭据。回退时保留独立工具入口。

## C7 性能与长时间运行

同机、同引擎和同负载记录首屏、更新批次、CPU、RSS、任务退出和长时间运行。分开记录引擎、网络和界面开销。按[主线性能标准](../../01-development-plan.md#性能验收)比较基线与候选。出现可重复退化时回退对应切片。

## 通用验证

Rust 改动按仓库流程执行以下检查。真实引擎、原生窗口、远程连接和 CI 分别记录结果。未执行的项目保留待验收。

```sh
cargo fmt --all -- --check
bash scripts/check-source-size.sh
bash scripts/check-log-convention.sh
cargo check-all
cargo clippy-all
cargo test --locked -p operlith-tool-container -- --test-threads=1
cargo test --locked -p operlith-infra-container-docker --lib -- --test-threads=1
cargo test-all
cargo build --locked -p operlith-bin --bin operlith
git diff --check
```

按独立提交回退。先回退后续依赖切片，再回退对应功能。保留现有只读限制、布局修复和已验证的数据边界。
