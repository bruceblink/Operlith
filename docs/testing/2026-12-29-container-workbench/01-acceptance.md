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

### 真实历史日志输出（任务 07）

2026-12-30，父提交 `ab4cdeab`，受测源码树 `e36db1e1663383b2ee0261dd6744043ee9430f8f`。使用 macOS ARM64、Rust stable 1.101.0 和本机 Docker Desktop。

专属 Linux ARM64 Alpine 3.20 容器使用缓存镜像 `sha256:d9e853e87e55526f6b2917df91a2115c36dd7c696a35be12163d44e6e2a4b6bc`。容器无网络。私有只读 Unix 代理仅允许本轮容器的必要读取。独立 Docker 回读确认原始 stdout 和 stderr 各含一个合成敏感标记。

真实 `ContainerService` 读取历史日志并脱敏，结果进入 GPUI 测试视图。测试使用实际输入和范围按钮，通过测试剪贴板核对筛选与全部内容。两个敏感行均被替换。测试使用生产快照的原子写入方法写入临时文件，并逐字节回读。

归档首轮代理未接收 Bollard 默认传入的 `since` 和 `until`。代理随后仅允许这两个参数各出现一次且值为 0。修正测试代理后，归档精确测试通过 1 项，耗时 0.11 秒。

主工作区精确测试通过 1 项，耗时 0.10 秒。只读请求计数为 version 成功 1 次、logs 成功 1 次。原始两流回读通过，专属容器、网络和卷均已清理。容器工具包 185 项通过、0 项失败、15 项忽略。格式、尺寸和日志检查、全目标检查、严格 Clippy、锁定构建和 Python 语法检查通过。全仓 `cargo test-all` 共 127 组，3,490 项通过、0 项失败、88 项忽略。真实用例单独执行。

#### 复现条件与命令

使用本机 Docker Unix socket 和已缓存的固定镜像。脚本创建专属无网络容器与私有只读代理，核对身份后运行精确测试。诊断日志写入 `target/container-log-output-evidence`。见[实验脚本](lab/run_log_output.py)。

```sh
rustup run stable rustc -Vv
python3 -B docs/testing/2026-12-29-container-workbench/lab/run_log_output.py \
  --target-dir "$(pwd -P)/target/container-log-output-build"
```

本项覆盖历史日志和临时文件写入。原生保存对话框、系统剪贴板和跨平台实窗仍待验收。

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

本项真实服务验证仅覆盖容器详情。镜像、网络和卷的真实详情当时仍待验证。原生窗口与跨平台验收仍待完成。离屏点击和合成图不能证明物理输入或原生布局。

### 镜像、网络和卷详情恢复（任务 08 第五项）

2026-12-30，父提交为 `bb5b2c7b`。未计说明文档的代码树为 `fbeff991aad3e31705d3126548d48efbadeb9ced`。本项仅增加测试与验收支持。独立复现步骤见[容器资源详情断连恢复](lab/02-resource-details.md)。

测试使用 macOS ARM64、Rust 1.101.0、Docker Desktop Engine 29.10.1 和 Compose v5.8.1。C0 专属 `alpine:3.20` 服务使用独立内网、只读空卷且无端口。代理过滤其他别名和非专属标签，移除卷的真实挂载点与驱动参数。

GPUI 离屏分别选中真实镜像、网络和卷。代理断连后限制过期详情。恢复在线后自动重读列表和同一详情，事件流恢复为 1。关闭详情后只回读列表。代理仅转发专属容器事件，未产生真实镜像、网络或卷变更事件。

从恢复在线计时，镜像列表和详情回读用时 792 ms，事件订阅用时 792 ms。网络分别为 721 ms 和 1,611 ms，卷分别为 742 ms 和 3,719 ms。共记录列表 15 次、详情 6 次、订阅 4 次、断开 3 次。无指标请求或拒绝。关闭后 30 ms，普通与事件挂起读取和活动流均归零。专属资源和代理已清理。时间仅为本轮观测。

主仓格式、尺寸、日志、全目标检查、严格 Clippy 和锁定工作区构建通过。`cargo test-all` 共 122 组，3,477 项通过、0 项失败、58 项忽略。容器工具 185 项通过、0 项失败、11 项忽略。另行运行的 12 项真实 Engine 与 Registry 测试和 19 项 Python 测试均通过。Apple ld `__eh_frame` 和 block 0.1.6 提示仍在。离屏结果不证明原生窗口、其他平台或 C2 全部通过。

### 专属网络删除事件（任务 08 第六项）

2026-12-30，候选父提交为 `de92c53c`。七个测试与复现文件对应 Git tree `c7762d33433a395c98fddbcb96f9c685d0c30bdc`。本项只增加测试和复现支持。步骤见[专属网络删除事件复验](lab/03-network-delete-event.md)。

macOS ARM64 使用 Docker Desktop Engine 29.10.1 和 Compose 5.8.1。独立内部网络具有专属标签且无附属容器。代理只读取已核对的网络和 C0 容器。GPUI 离屏先消费容器引导事件，再选中网络详情。删除专属网络后不手动刷新，检查真实网络事件驱动列表变空并关闭旧详情。

归档首轮因代理启动路径遗漏导入而失败，尚未运行 GPUI 测试。补充离线启动检查后，Python 26 项通过。复跑网络事件与列表请求各增加 1 次，删除至列表和详情更新用时 420 ms。关闭后两类会话与代理活动流在 55 ms 内归零。无指标请求或拒绝。专属网络、容器和私有目录均已清理。时间仅为本轮观测。修正未改变产品功能。

主仓复跑真实测试 1 项通过，用时 1.62 秒。删除至可见结果为 435 ms。网络事件增加 1 次，列表请求从 4 次增至 5 次。详情请求共 1 次，订阅 1 次，拒绝和指标请求均为 0。关闭后两类会话与代理活动流在 30 ms 内归零。专属网络、容器、代理和私有目录均已清理。七文件复跑前后 SHA 一致，主仓 Python 26 项通过。

主仓 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all` 和 `cargo build --workspace --locked` 通过。全仓 `cargo test-all` 共 122 组，3,483 项通过、0 项失败、63 项忽略。容器工具 185 项通过、0 项失败、12 项忽略。真实专项测试和 Python 26 项另行运行，不与全仓数字相加。

同一候选使用共用代理复验旧容器事件路径，真实测试 1 项通过，用时 35.39 秒。容器回读 445 ms，断连后标记过期 517 ms，自动重连与回读 671 ms。丢弃一条真实容器事件后，周期核对在 30.241 秒完成。事件接口返回 403 后转为周期核对，手动刷新重新订阅。代理转发容器事件 2 次、网络事件 0 次，订阅 3 次。关闭后 57 ms 活动流归零。专属容器与代理已清理。时间仅为本轮观测。

离屏结果不证明原生窗口、物理输入或其他平台已验收。

### 端点切换与旧读取取消（任务 08 第七项）

2026-12-30，父提交为 `5c181f23`。测试与复现源码树为 `e42bf62b6530ff93b2da85ccdcd6d4654b77d3a1`。macOS ARM64 使用 Rust 1.101.0、Docker Desktop Engine 29.10.1。步骤见[端点切换复验](lab/04-endpoint-switch.md)。

同一引擎通过两个隔离 Unix 地址访问。两个 Compose 项目各有本轮专属容器。GPUI 离屏使用同一 profile ID，实际测试草稿连接并采用目标 B。目标 A 的列表响应已由代理读取并暂缓发送。切换后，目标 B 的列表和详情回读正确。释放等待后，A 的旧读取已取消，B 的结果保持不变。

归档精确测试 1 项通过，耗时 0.89 秒。代理记录 held、hold_attempts、hold_cancelled 各 1 次。hold_sent 和 hold_expired 均为 0，pending 与 active 均为 0。专属资源和私有目录已清理。A 的响应未送达界面，因此此项证明旧读取取消和目标隔离，不能证明实际迟到回调的处理。其余竞态保留已有合成测试证据。

主仓 `e42bf62b` 的真实服务测试 1 项通过，耗时 0.74 秒。A 初读 25 ms，延迟确认 20 ms。B 草稿测试 31 ms、列表 26 ms、详情 24 ms。释放 A 用时 29 ms。代理 held、attempts、cancelled 各 1 次，sent、expired 均为 0。旧会话读取与关闭后的流均归零。两个项目的容器、网络、卷及代理均已清理。七文件复跑前后 SHA 一致，主仓 Python 30 项通过。时间仅为本轮观测。

容器工具定向测试 185 项通过、0 项失败、13 项忽略。真实用例在常规测试中忽略，已单独执行。主仓格式、尺寸和日志检查、全目标编译检查、严格 Clippy 与锁定工作区构建均通过。全仓 `cargo test-all` 共 122 组，3,483 项通过、0 项失败、66 项忽略。定向和真实测试另行计数。

```sh
cargo +stable test --locked --offline -p operlith-tool-container --lib -- --test-threads=1
(cd docs/testing/2026-12-29-container-workbench/lab && \
  python3 -B -m unittest -q test_endpoint_hold test_network_event_proxy test_event_proxy test_resource_proxy)
cargo fmt-check
make size-check log-check
cargo check-all
cargo clippy-all
cargo build --workspace --locked
cargo test-all
```

### 详情权限拒绝与手动重读（任务 08 第八项）

2026-12-30，父提交为 `75f0a2bc`。候选代码树为 `92b6f907d036db6d641de576d55c263bfbd7f637`。复现步骤见[容器详情权限拒绝复验](lab/05-detail-permission.md)。本项仅增加测试与复现支持。

本项使用 macOS ARM64 和 Rust stable 1.101.0。Docker Engine 29.10.1 提供专属容器的真实列表、详情、指标与事件。只读代理仅对该容器的详情请求注入 HTTP 403。离屏测试先暂停容器并等待授权回读完成，随后开启拒绝模式并恢复容器运行。详情被拒后，列表保留该行，详情和指标清空。恢复代理后，离屏测试点击同一行重新读取。

归档首轮因首次事件的全量回读与拒绝模式交错而失败。修正测试顺序后，归档复跑通过。主仓精确测试 1 项通过，Rust 耗时 2.25 秒。授权暂停回读 386 ms，详情拒绝 97 ms，手动重开 27 ms，退出 53 ms。代理记录列表 3 次、详情 4 次、指标 1 次、拒绝 1 次、真实事件转发 2 次、订阅 1 次，关闭后活动流为 0。专属容器、网络、卷和私有目录均已清理。时间仅为本轮观测。

容器工具常规测试 185 项通过、0 项失败、14 项忽略。代理常规测试 32 项通过。工作区 `cargo test-all` 共 124 组，3,485 项通过、0 项失败、71 项忽略。真实专项测试单独执行。主仓格式、尺寸和日志检查、全目标检查、严格 Clippy 与锁定工作区构建通过。

本项验证代理返回 403 时的界面处理。真实 Engine 授权变化和独立引擎隔离的后续结果见[第十五项](#真实详情授权变化任务-08-第十五项)和[第十三项](#双引擎事件与请求隔离任务-08-第十三项)。原生窗口结果见[第九项](#原生窗口状态与代理断线恢复任务-08-第九项)。跨平台验收待完成。

### 原生窗口状态与代理断线恢复（任务 08 第九项）

正式 Debug 候选为 `8f8bd0d7`。环境为 macOS 27.2.1 ARM64、Rust stable 1.101.0 和 Docker Desktop Engine 29.10.1 linux/ARM64。测试使用独立签名的临时应用包、启动包装器和隔离应用数据。原生窗口为 1440×922，使用浅色主题。通过辅助功能接口和模拟点击操作窗口，未验证物理键鼠或输入法。

本轮仅访问 C0 专属合成容器和只读代理。列表、详情和事件来自真实 Engine，`/info` 使用合成响应。代理限制其他请求，因此概览显示资源不存在。进入容器列表后，窗口显示唯一的专属容器。

打开详情后暂停该容器，没有点击刷新。代理的转发、列表、详情计数由 0/7/2 变为 1/8/3。原生列表显示 `Paused`，详情显示已暂停。随后仅让代理离线，活动流归零。真实 Engine 恢复容器运行后，窗口保留旧行和详情，显示已断开及数据可能过期，并禁用详情操作。

代理恢复在线后，窗口未执行手动刷新。约 316 ms 的本轮观测内，事件订阅由 1 增至 2，列表由 9 增至 10，详情由 3 增至 4。窗口显示已连接和运行中的所选详情，旧指标仍标为过期。时间仅为本轮观测。

退出窗口和进程后，最终代理状态为在线，活动流为 0。订阅 2 次、事件转发 1 次、列表 11 次、详情 5 次、指标 7 次。离线请求 7 次、离线流 1 次。专属容器、网络、卷均为 0，代理已退出，私有应用数据目录和临时应用包已删除。

隔离服务和代理的准备方式参见[事件断连与恢复](lab/01-event-recovery.md)。临时包基于[原生验收打包脚本](../../../scripts/macos/package-acceptance.sh)的结构，再加入本轮启动包装器和私有配置。本轮覆盖同一 Engine 下代理断线与原生窗口的自动恢复。独立引擎和真实详情授权的后续离屏结果见[第十三项](#双引擎事件与请求隔离任务-08-第十三项)和[第十五项](#真实详情授权变化任务-08-第十五项)。跨平台验收仍待完成。

### 在途列表与事件补读（任务 08 第十项）

基线为 `f1ec57bf`，测试源码树为 `38d237f1875ea669f5f743856e3143ec6db58092`。本项只新增一个默认忽略的 GPUI 离屏实服回归及测试模块声明。使用 macOS ARM64、Rust stable 1.101.0 和 Docker Desktop Engine 29.10.1 Linux ARM64。C0 专属 `alpine:3.20` 容器无网络、端口或挂载。代理复用现有只读接口。

首轮准备脚本因短 ID 与完整 ID 不一致而安全停止。未执行用例。核对归属并清理专属资源后，改用完整 ID。归档精确测试 1/1 通过，耗时 3.11 秒，退出等待 30 ms。主仓精确测试 1/1 通过，耗时 3.12 秒，退出等待 22 ms。

测试先稳定运行状态。暂停事件触发第 4 次列表读取，代理暂缓交付真实的暂停快照。恢复事件在此期间转发。保持旧响应挂起并推进约 500 ms 的测试时钟，覆盖两个 250 ms 的配置检查间隔。列表请求数仍为 4。释放响应后，离屏视图先应用旧暂停快照，再通过第 5 次自动读取恢复运行状态。主仓本轮观察暂停触发旧列表用时 147 ms，自动补读用时 402 ms。总测试早于 30 秒周期核对，期间没有手动刷新。

代理记录订阅 1 次、转发 4 次（含引导事件 2 次）、列表 5 次。丢弃、拒绝、详情和指标请求均为 0。挂起、尝试发送和成功发送各 1 次，取消和超时均为 0。活动流、两会话待处理读取、专属容器、网络、卷和私有目录均已清理或归零。代理离线测试 30 项通过。

容器工具库常规测试 185 项通过、0 项失败、17 项忽略。主仓 `cargo fmt --all -- --check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all` 和 `cargo build --workspace --locked` 均通过。全仓 `cargo test-all` 共 131 组，3,495 项通过、0 项失败、99 项忽略。新增实服用例在常规测试中默认忽略，已单独运行并通过。构建仍有 Apple 链接器 `__eh_frame` 和 block v0.1.6 的未来兼容提示。

#### 复现命令

先按 [C0 专用服务准备](../2026-12-29-container-c0/lab/stream-test.md#准备专用服务)新建本轮 stream。参考[实验 04](lab/04-endpoint-switch.md#准备)核对本机上下文、完整 ID、名称和三个标签，不创建第二个目标。按[事件实验准备](lab/01-event-recovery.md#准备)创建私有目录。在第一终端运行 `python3 -B "$PROXY_LAB/endpoint_proxy.py" "$RUN_DIR" "$STREAM_ID"`，保持代理运行。

在第二终端使用本轮绝对目录和完整 ID。缺少身份或代理状态不符时停止。

```zsh
read "REPO_DIR?请输入仓库绝对路径 "
read "RUN_DIR?请输入本轮私有目录 "
read "STREAM_ID?请输入本轮完整容器 ID "
[[ -f "$REPO_DIR/Cargo.toml" && ${#STREAM_ID} -eq 64 && "$STREAM_ID" != *[!0-9a-f]* ]] || exit 1
cd "$REPO_DIR" || exit 1
rustup run stable rustc -Vv
DOCKER_HOST="unix://$RUN_DIR/engine.sock" OPERLITH_TEST_STREAM_ID="$STREAM_ID" \
  cargo +stable test --offline --locked -p operlith-tool-container --lib \
  view::event_recovery_live_tests::inflight_tests::real_list_reconciles_event_during_held_response \
  -- --ignored --exact --nocapture --test-threads=1
```

要求精确运行并通过 1 项。核对 `stats.json` 中的挂起、发送及活动流计数。测试结束后在第一终端按 Ctrl+C 停止代理，按[事件实验清理](lab/01-event-recovery.md#清理)核对并清理本轮资源。本项不验证不同实体引擎、真实授权变化、原生物理输入或跨平台行为。

### 容器重启回读与指标失效（任务 08 第十一项）

基线为 `ef22c0f1`，最终代码树为 `8641a5c0f5e4db0987ea9ba078e6dd199a20f54c`。使用 macOS ARM64、Rust stable 1.101.0、Docker Desktop Engine 29.10.1 Linux ARM64 和 Compose 5.8.1。C0 专属 `alpine:3.20` 容器无网络、端口或挂载。只对核对完整 ID、名称和三个标签的容器执行 `docker container restart`。

重启后容器 ID 不变。独立 Docker CLI 回读确认 `.State.StartedAt` 已变化。真实红例 1 项失败、0 项通过，耗时 2.52 秒。事件触发的详情回读用时 57 ms，返回新启动时间。此时指标请求数仍为 2，旧样本、CPU 基准和持续采样任务仍被视为有效。

修复比较同一容器两次有效的 Inspect 启动时间。时间变化时，旧样本保留并标为过期，趋势和 CPU 基准清空，在途指标请求取消，原持续采样停止。缺失、零或无效时间不能用于确认重启。暂停但未重启时保留可用指标。

新增可选 UTC 启动时间字段，兼容旧 JSON。驱动映射测试覆盖缺失、零和无效值。受控 GPUI 测试核对迟到结果不能恢复旧样本。真实容器上的新采样证据见[重启后的指标基准](#容器重启后的指标基准任务-09-第七项)。

最终树按职责拆分实服测试，保留原有行为与断言。38 项离线代理测试通过，覆盖事件、端点、权限、资源、网络事件、网络指标和指标换选。

最终树真实重启测试通过 1/1，耗时 9.88 秒。从重启命令返回到详情回读用时 64 ms，仅为本轮观测。代理转发 6 次，列表和详情各 3 次，指标 4 次，订阅 1 次。活动流和拒绝均为 0。视图关闭用时 61 ms，专属资源已清理。

最终树的全仓 `cargo test-all` 共 132 组，3,503 项通过、0 项失败、107 项默认忽略。真实测试单独运行。Rust stable 1.101.0 下，`cargo fmt --all -- --check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all` 和 `cargo build --workspace --locked` 均通过。Python 语法与帮助检查通过。锁定构建仍有既有 Apple ld `__eh_frame` 和 block v0.1.6 提示。

### 在途列表期间的事件乱序重放（任务 08 第十二项）

基线为 `8506373d`，最终代码树为 `aeea137f8e716d57e3ecf74157ddd6785c81f0fd`。使用 macOS ARM64、Rust stable 1.101.0、Docker Desktop Engine 29.10.1 Linux ARM64 和 Compose 5.8.1。已缓存的 `alpine:3.20` C0 专属容器无网络、端口或挂载。生产事件处理未改。

真实 Docker pause 事件触发列表读取。只读代理暂缓交付已核对的暂停快照。真实 unpause 事件随后到达代理并暂存。代理按指令交替写出 unpause 和旧 pause，最后一帧为旧 pause。这是代理对两条真实事件的有界重放。

测试先推进约 500 ms，重放完成后再推进约 750 ms 的测试时钟。挂起期间列表请求未并发增加。释放后，离屏视图先应用旧暂停快照，再自动补读一次，恢复运行状态。独立 Docker inspect 核对同一容器的运行状态。随后观察 1 秒，没有追加列表读取。测试早于 30 秒周期核对，期间没有手动刷新。

代理写出计数表示代理完成写入，不能证明应用逐帧解码。视图断言核对最终状态与一次补读。应用层四位原子失效集合合并资源类别。此项不测进程 RSS，也不证明 Bollard 原始事件传输有字节上限。

首轮真实重放测试通过。最终树复验通过 1/1，耗时 5.38 秒。重放写完用时 448 ms，释放后补读用时 393 ms，退出用时 30 ms，均为本轮观测。

代理原样转发 3 帧，其中 2 帧为引导事件，1 帧为挂起期间的 pause。代理捕获 pause 和 unpause 各 1 帧，单独暂存 unpause 1 帧，重放写出 20,000 帧。列表请求数从 3 增至 4，释放后增至 5。挂起和释放各 1 次。活动流、拒绝、详情和指标请求均为 0。

同一最终树复跑[单事件在途补读](#在途列表与事件补读任务-08-第十项)通过 1/1，耗时 3.13 秒，释放后补读 410 ms，退出 50 ms。[容器重启指标](#容器重启后的指标基准任务-09-第七项)复跑通过 1/1，耗时 9.77 秒，重启后详情回读 69 ms，退出 20 ms。三轮专属资源和会话均已清理。

41 项 Python 离线代理测试、语法检查和两个入口的帮助检查均通过。测试覆盖事件、端点、权限、资源、网络事件、网络指标和指标换选。

最终树的全仓 `cargo test-all` 共 132 组，3,503 项通过、0 项失败、108 项默认忽略。真实测试单独运行。格式、尺寸、日志检查、`cargo check-all`、严格 `cargo clippy-all` 和 `cargo build --workspace --locked` 均通过。锁定构建仍有既有 Apple ld `__eh_frame` 和 block v0.1.6 提示。

#### 复现命令

使用本机 Docker Desktop 的 ARM64 引擎和已缓存镜像。脚本核对专属 C0 容器身份，运行精确测试后清理资源。测试只暂停和恢复本轮容器。

```sh
rustup run stable rustc -Vv
python3 -B docs/testing/2026-12-29-container-workbench/lab/run-event-replay.py \
  --target-dir "$PWD/target"
```

### 双引擎事件与请求隔离（任务 08 第十三项）

本项使用 Docker Desktop 的 Engine A 和本机 Lima 虚拟机中的独立 Docker Engine B。第七项记录同一 Engine 的双代理切换。两边各创建一个同名 C0 容器，完整容器 ID 和 Engine ID 必须不同。

本轮准备核对 A 为 Docker Desktop 29.10.1 Linux ARM64，内核为 `7.0.14-linuxkit`。B 使用 Lima 2.3.2 和 VZ，来宾 Docker Engine 为 29.10.2 Linux ARM64，内核为 `7.0.0-48-generic`。两个 Engine 的 ID 不同。B 启动时没有容器。来宾的 `findmnt` 未发现 virtiofs、9p 或 sshfs 挂载。B 的 socket 由系统创建为 0600，私有根目录为 0700。镜像导入后，两边 Alpine 的 ID、系统和架构一致。

基线为 `7e110f0e`，最终代码树为 `f931a0c4f778b52c00a5abb6beaeb8b252fd0e31`。双引擎真实测试通过 1/1，耗时 2.00 秒。A 列表挂起确认用时 25 ms。B 草稿测试、列表和详情读取分别用时 24、23、28 ms。释放 A 响应用时 21 ms。时间仅为本轮观测。

A 代理记录 hold_attempts=1、hold_cancelled=1、hold_sent=0、hold_expired=0。A 列表请求取消，未将挂起响应送入新视图。A 列表共 2 次、订阅 1 次、活动流为 0。B 的真实暂停与恢复事件驱动列表和同一 B 详情回读，分别用时 412 和 446 ms。两次均早于周期核对。退出后四类驱动待处理读取均为 0。

同树复跑[事件乱序重放](#在途列表期间的事件乱序重放任务-08-第十二项)通过 1/1，耗时 5.42 秒，退出 25 ms。全仓 `cargo test-all` 共 132 组，3,503 项通过、0 项失败、109 项默认忽略。真实测试另计。格式、尺寸、日志、全目标检查、严格 Clippy、锁定构建、Python 语法与帮助检查及 43 项离线代理测试均通过。

两边 C0 专属容器、网络和卷均已清理。临时 B 虚拟机已停止并删除，socket、私有目录和回环 SSH 监听均已消失。宿主 Docker context 仍只有 `default` 和 `desktop-linux`。Lima 公共下载缓存保留。

#### 准备和复现

需要 macOS ARM64、官方 Lima 2.3.2、Docker Desktop 的本机 `desktop-linux` 和本地缓存的 `alpine:3.20`。Lima 首次准备会下载 Ubuntu 镜像。以下命令使用独立私有实例目录，不创建或切换 Docker context。上下文、镜像或路径不符时停止。

```zsh
(
  set -eu
  umask 077
  unset DOCKER_HOST DOCKER_CONTEXT DOCKER_TLS_VERIFY DOCKER_CERT_PATH
  [[ "$(uname -s)" == Darwin && "$(uname -m)" == arm64 ]] || exit 1
  [[ "$(docker context inspect desktop-linux --format '{{.Endpoints.docker.Host}}')" == "unix://$HOME/.docker/run/docker.sock" ]] || exit 1
  limactl --version
  [[ "$(limactl --version)" == *"2.3.2"* ]] || exit 1
  TMP_ROOT=$(cd /tmp && pwd -P)
  VM_ROOT=$(mktemp -d "$TMP_ROOT/ol08vm.XXXXXXXX")
  print -r -- "本轮私有目录=$VM_ROOT"
  printf '%s\n' operlith-08-engine-b > "$VM_ROOT/.operlith-08-engine-b"
  export LIMA_HOME="$VM_ROOT/lima" XDG_CACHE_HOME="$VM_ROOT/cache"
  mkdir -p "$LIMA_HOME" "$XDG_CACHE_HOME"
  limactl start --name=engine-b --vm-type=vz --cpus=2 --memory=4 \
    --disk=16 --mount-none --tty=false --timeout=8m template:docker-rootful
  SECOND_SOCKET="$LIMA_HOME/engine-b/sock/docker.sock"
  [[ -S "$SECOND_SOCKET" && "$(stat -f '%Lp %u' "$SECOND_SOCKET")" == "600 $(id -u)" ]] || exit 1
  [[ "$(cd "$(dirname "$SECOND_SOCKET")" && pwd -P)/docker.sock" == "$SECOND_SOCKET" ]] || exit 1
  docker --context desktop-linux image inspect alpine:3.20 --format '{{.Id}} {{.Os}} {{.Architecture}}'
  docker --context desktop-linux image save -o "$VM_ROOT/alpine.tar" alpine:3.20
  docker --host "unix://$SECOND_SOCKET" image load -i "$VM_ROOT/alpine.tar"
  A_IMAGE=$(docker --context desktop-linux image inspect alpine:3.20 --format '{{.Id}} {{.Os}} {{.Architecture}}')
  B_IMAGE=$(docker --host "unix://$SECOND_SOCKET" image inspect alpine:3.20 --format '{{.Id}} {{.Os}} {{.Architecture}}')
  [[ "$A_IMAGE" == "$B_IMAGE" && "$A_IMAGE" == "sha256:d9e853e87e55526f6b2917df91a2115c36dd7c696a35be12163d44e6e2a4b6bc linux arm64" ]] || exit 1
  python3 -B docs/testing/2026-12-29-container-workbench/lab/run-distinct-engines.py \
    --second-socket "$SECOND_SOCKET" --target-dir "$PWD/target"
)
```

在项目根目录执行。脚本核对两边 Engine ID、专属容器身份和资源范围。脚本只清理两边本轮 C0 项目。随后在原终端输入本轮私有目录，核对该目录标记、所有者、权限与实例身份。确认仅有本轮实例后，在该私有 `LIMA_HOME` 下停止并删除 `engine-b`。确认实例和 socket 均已消失，再清理本轮私有目录。失败或身份不符时停止，不操作其他实例。

```zsh
read "VM_ROOT?请输入本轮私有目录 "
TMP_ROOT=$(cd /tmp && pwd -P)
[[ "${VM_ROOT:h}" == "$TMP_ROOT" && "${VM_ROOT:t}" == ol08vm.* && ! -L "$VM_ROOT" ]] || exit 1
[[ "$(stat -f '%Lp %u' "$VM_ROOT")" == "700 $(id -u)" && "$(cat "$VM_ROOT/.operlith-08-engine-b")" == operlith-08-engine-b ]] || exit 1
(
  set -eu
  setopt pipefail
  export LIMA_HOME="$VM_ROOT/lima" XDG_CACHE_HOME="$VM_ROOT/cache"
  limactl list --json | python3 -B -c '
import json, sys
rows = [json.loads(line) for line in sys.stdin if line.strip()]
if len(rows) != 1 or rows[0]["name"] != "engine-b" or rows[0]["dir"] != sys.argv[1]:
    raise SystemExit("实例归属不匹配")
' "$LIMA_HOME/engine-b"
  limactl stop engine-b
  limactl delete engine-b
  [[ ! -e "$LIMA_HOME/engine-b" && ! -S "$LIMA_HOME/engine-b/sock/docker.sock" ]] || exit 1
)
```

确认私有目录只含本轮生成的 Lima 实例数据、私有缓存、镜像归档和标记后再删除。macOS 上 Lima 的公共下载缓存位于用户标准缓存目录，`XDG_CACHE_HOME` 不覆盖该位置。清理本轮实例时保留公共下载缓存。独立引擎不等于真实授权策略变化。其他平台和原生窗口仍需单独验收。

### 守护进程停启与自动恢复（任务 08 第十四项）

基线为 `9e6bba5b419264e399bb68b926de3390324eada2`，未计说明文档的代码树为 `6fefc94b2842c1a67090dad6b2bb8c5ba2cbbcdf`。候选环境为 macOS ARM64、Rust stable 1.101.0（`4fe83d837`）。私有 Lima 2.3.2 使用 VZ 和 rootful Docker Engine 29.10.2 Linux ARM64，内核为 `7.0.0-48-generic`。来宾无宿主挂载，只运行本轮 C0 容器。`live-restore` 已禁用，镜像与第十三项相同。宿主 Docker Desktop 29.10.1 未执行停启动作。

真实 GPUI 离屏测试通过 1/1，耗时 14.99 秒。初次列表和详情分别用时 29 和 28 ms。停止服务与套接字后，`/_ping` 不再响应。视图保留旧列表与选中详情，标记过期，并禁止详情重读。停止与视图过期确认用时 10,951 ms。从发出启动请求到视图完成列表与同一选中详情的自动回读，用时 1,028 ms，无需手动刷新。后续真实暂停和恢复事件的回读分别用时 346 和 449 ms，均早于周期核对。时间仅为本轮观测。

控制程序确认同一次来宾启动和同一 Engine，服务启动标识已变化，专属容器 ID 不变且启动时间变化。退出后两类会话的待处理读取均为 0。前一次运行因任务中断未写完停机回执，无法判断应用恢复结果。本次从空闲的私有 Engine 开始。测试后已清理专属资源和控制目录。临时虚拟机已停止并删除，私有根目录和套接字已消失，回环 SSH 监听已关闭。宿主 Docker context 保持正常。Lima 公共下载缓存保留。

全仓 `cargo test-all` 共 132 组，3,503 项通过、0 项失败、110 项忽略。真实测试单独计数。`cargo fmt --all -- --check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all`、`cargo build --workspace --locked` 和 46 项 Python 离线单测均通过。构建保留既有 Apple linker 和第三方 block 兼容性警告。真实详情授权的后续结果见[第十五项](#真实详情授权变化任务-08-第十五项)。原生窗口的其他场景和跨平台仍待验收。

同一代码树单独复跑[第十二项](#在途列表期间的事件乱序重放任务-08-第十二项)真实事件乱序重放，1/1 通过，耗时 5.44 秒。补读用时 446 ms，退出用时 74 ms，专属资源已清理。宿主仅对专属容器执行暂停与恢复，Docker Desktop 服务未停启。

#### 复现条件与命令

按[第十三项](#双引擎事件与请求隔离任务-08-第十三项)准备私有 Lima 实例和固定的 `alpine:3.20` 镜像。控制程序要求 `limactl` 位于 `$VM_ROOT/tool/bin`。将官方 ARM64 Lima 2.3.2 完整解包到 `$VM_ROOT/tool`，并使用该目录的 `bin/limactl` 启动实例。本轮使用的归档 SHA256 为 `40fcf4757d218735382c25ac69b82eb6cff87e85f55eb476352372080d92cf51`。运行前确认私有引擎无容器且未启用 `live-restore`。脚本创建本轮专属容器，停机前再次核对只有该容器。

在项目根目录执行。`SECOND_SOCKET` 为私有实例的套接字路径。脚本核对实例和引擎身份，停启来宾 Docker 服务并清理本轮容器。结束后按第十三项的步骤核对实例归属，使用同一 `limactl` 停止并删除实例。宿主 Docker context 保持不变。

```zsh
python3 -B docs/testing/2026-12-29-container-workbench/lab/run-daemon-restart.py \
  --second-socket "$SECOND_SOCKET" --target-dir "$PWD/target"
```

### 真实详情授权变化（任务 08 第十五项）

基线为 `b4ccd5ffbdfefdc5d2c423b42cc3178b68ce2978`，未计说明文档的代码树为 `aa71a917e43f30f7ad99ce12f98bfc928a3a60e3`。使用 macOS 27.2.1 ARM64 和 Rust stable 1.101.0（`4fe83d837`）。私有 Lima 2.3.2 使用 VZ，来宾运行 rootful Docker Engine 29.10.2 Linux ARM64，内核为 `7.0.0-48-generic`。来宾无宿主挂载，Engine 无 TCP 监听。镜像与第十四项相同。宿主 Docker Desktop 29.10.1 未执行授权配置变更。

实验使用 [Docker 授权插件](https://docs.docker.com/engine/extend/plugins_authorization/)，仅拒绝指定完整容器 ID 的 GET 详情请求。安装和卸载插件时重启私有 Docker 服务。实际允许、拒绝和恢复期间，服务启动标识、Engine ID 和 C0 容器 ID 保持一致。直接通过 Unix 套接字请求详情，HTTP 状态依次为 200、403、200。插件记录同一目标详情允许 17 次、拒绝 2 次。拒绝次数包含直接探测和视图回读各一次。

真实 GPUI 离屏测试 1/1 通过，耗时 2.75 秒。真实暂停事件触发详情回读，329 ms 后视图提示权限不足，保留可读列表并清除选中详情、旧指标和历史。恢复策略后，视图未自动显示旧详情。点击同一行后，26 ms 内重新读取详情。后续真实恢复运行事件在 61 ms 内更新列表和详情。退出后两类会话的待处理读取均为 0，退出用时 1 ms。时间仅为本轮观测。

全仓 `cargo test-all` 共 132 组，3,503 项通过、0 项失败、111 项默认忽略。真实授权测试单独执行。48 项 Python 离线单测、Rust 格式、源码尺寸、日志规范、全目标检查、严格 Clippy 和锁定构建均通过。构建保留既有 Apple linker 和第三方 block 兼容性警告。脚本已清理专属容器并恢复来宾原 Docker 配置。复核时 Docker 服务和套接字均运行，容器数为 0。来宾的测试授权目录、套接字、插件配置和服务单元均已清理。完整认证身份、其他原生窗口场景和跨平台仍待验收。

临时虚拟机已停止并删除。私有根目录、套接字和回环 SSH 监听均已消失。宿主 Docker Desktop 29.10.1 和原有 context 正常。Lima 公共下载缓存保留。

#### 复现条件与命令

按[第十四项](#守护进程停启与自动恢复任务-08-第十四项)准备私有 Lima 实例、完整官方 Lima 工具和固定镜像。来宾需有 Python 3 和 systemd。运行前确认私有 Engine 无容器。`SECOND_SOCKET` 为私有实例的套接字路径。脚本核对身份后安装插件，验证授权变化，清理专属资源并恢复来宾配置。结束后按第十四项的步骤清理私有实例。

```zsh
python3 -B docs/testing/2026-12-29-container-workbench/lab/run-engine-authz.py \
  --second-socket "$SECOND_SOCKET" --target-dir "$PWD/target"
```

### 单次指标缺失值（任务 09 第一项）

2026-12-30，基线为 `3fdfbbd6`。未计说明文档的候选 Git tree 为 `aa4d3c69511347a24f763ea40ab297979d4729ec`。5 项映射回归在修复前失败，修复后通过。复现步骤见[事件断连与恢复](lab/01-event-recovery.md)。

网络收发分别汇总。任一接口缺少对应计数、没有接口或求和溢出时，该方向显示未知。明确返回的 0 保留。Windows `commitbytes` 不能代替实际内存使用量和上限。继续支持 `privateworkingset`。

上一次 CPU 采样时间明确无效、与当前相同或晚于当前时，CPU 值未知。在线 CPU 数量或增量无效时同样显示未知。旧响应缺少 `preread` 但计数齐全时保留兼容处理。当时相邻 CPU 样本、过期状态和持续采样仍待验证。

主仓在 C0 无网络的 `alpine:3.20` 专属容器上执行单次指标。GPUI 离屏点击后 25 ms 返回有效采样时间、内存用量、上限和百分比。首个 CPU 样本与无网络的收发量均未知。6 秒内没有追加采样，`stats_requests` 为 1。关闭视图后 30 ms，普通与事件待处理读取和活动事件流均归零。代理和专属容器已清理。Windows 内存行为仅由合成响应验证。主仓 Python 10 项测试通过。时间仅为本轮观测。

列表恢复、已选详情和单次指标分三轮创建资源。每轮实际运行 1 项且 1 项通过，均已清理。另有 6 项外部服务测试通过，合计 9 项。三轮的精确命令见[复现说明](lab/01-event-recovery.md)。

主仓 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all`、`cargo build --workspace --locked` 和 `cargo test-all` 均通过。全仓 122 组，3,457 项通过、0 项失败、55 项忽略。9 项真实服务测试和 10 项 Python 测试独立计数。构建仍有 Apple ld `__eh_frame` 和 block 0.1.6 兼容性提示。

### 手动相邻采样与过期提示（任务 09 第二项）

2026-12-30，基线为 `22d0eb6a`。未含说明文档的候选 Git tree 为 `97894f3fd32905c1c614eb1405856ea5c7fc4388`。旧实现对同一容器发出两次单次请求，第二次 CPU 仍为未知。修复后保留旧驱动的兼容入口，优先使用引擎百分比。缺少百分比时，只比较当前会话中同一容器的相邻有效计数。采样时间须递增，在线 CPU 数须一致，系统计数增量须为正。计数回退时不计算。合法的 0 和多核超过 100% 的结果均保留。

读取失败或断连会清除计算基准。已显示的样本保留采样时间并标为过期，列表恢复不会使旧样本变新。下一次手动读取成功后清除过期提示。换选、关闭与权限拒绝清除对应样本。5 项 GPUI 定向回归覆盖相邻计数、时间与计数异常、失败后重试、权限与迟到回复，以及 A→B→A 不复用基准。

真实测试使用 macOS ARM64、Rust stable 1.101.0 和 Docker Desktop Engine 29.10.1。专属 C0 容器无网络。GPUI 离屏间隔至少 1.1 秒手动刷新两次，随后通过代理模拟断连和重连，再手动刷新两次。每次只发一个采样请求。四次 CPU 依次为未知、有效、未知、有效。列表恢复后，第三次采样成功前仍显示过期。关闭视图后 30 ms，待处理读取和活动流均为零。时间仅为本轮观测。

另用临时 GPUI Metal 离屏样例加载实际 Shell、顶栏、侧栏和展开的 Engine 草稿行。三个尺寸 1008×672、1024×768、1440×900 各验证明暗主题和三种合成状态，共 18 个场景。首样本 CPU 未知，多核样本为 125.5%，重连后旧样本标为过期。按钮均在窗口内且无重叠。逐段滚动生成 298 张图，Vision 核对采样时间、CPU、内存、累计收发和过期提示均可读。最小窗口正文高 53.5 个逻辑像素，需独立滚动。此结果不代表原生实窗或真实业务值。

列表恢复、已选详情、单次指标和相邻指标四轮分别重建并清理专属服务。每轮精确运行 1 项并通过。另 6 项 Engine 和 Registry 真实服务测试通过，共 10 项。Python 代理测试独立运行 10 项。第四轮测试名和清理步骤见[复现说明](lab/01-event-recovery.md)。

主仓 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all`、`cargo build --workspace --locked` 和 `cargo test-all` 均通过。全仓 122 组，3,468 项通过、0 项失败、56 项忽略。真实测试和 Python 测试独立计数。Apple ld 的 `__eh_frame` 和 block 0.1.6 兼容性提示仍存在。

### 持续采样与退出（任务 09 第三项）

2026-12-30，基线为 `5d82942e`。未计说明文档的代码树为 `943376d63e2bd2929d0fe5fdf3ed7e2b63770dcd`。9 项新增 GPUI 回归通过。修复前启动无采样按钮，初版窄屏详情滚动区为零。修复后保留分页位置，窄屏标题与操作位于同一行。

正常列表刷新不停止采样。局部详情失败不改变全局连接状态，但会停止活动采样。换选、切换端点、隐藏和关闭均停止采样。停止后保留已授权样本，切回不自动重启。权限失效清除对应数据。

真实测试使用 macOS ARM64、Rust 1.101.0 和 Docker Desktop Engine 29.10.1 的 C0 专属容器。第五轮首次请求用时 28 ms，约 5,000 ms 后读取第二份。全程 4 次请求。停止、离开、切回和关闭后各观察 6 秒，均无追加请求。关闭回收用时 25 ms，活动流与挂起读取均归零。专属资源已清理。时间仅为本轮观测。

合成驱动的 GPUI Metal 离屏验收覆盖真实 Shell 的三个尺寸和明暗主题，共 6 个场景、25 张图。360×640 独立工具双主题另有 8 张图。开停、单次互斥、样本保留、关闭、导航切回不重启和窄屏长内容滚动到底均通过。全部图的文字识别核对和哈希检查通过。离屏与合成数据不能证明原生窗口和真实指标值。

主仓 `cargo fmt-check`、`make size-check log-check`、`cargo check-all`、`cargo clippy-all`、`cargo build --workspace --locked` 和 `cargo test-all` 通过。全仓 122 组，3,477 项通过、0 项失败、57 项忽略。容器工具 185 项通过、10 项忽略，Shell 定向 30 项通过。Python 10 项通过。另行运行的 11 项真实 Engine 与 Registry 测试全部通过，含五轮 C0 测试。定向与全仓数量不相加。Apple ld `__eh_frame` 和 block 0.1.6 兼容性提示仍在。见[复现说明](lab/01-event-recovery.md)。

### 双容器指标切换（任务 09 第四项）

2026-12-30，父提交为 `e43adb87`，候选源码树为 `66e7443c258dbf55c1aaae6fe0e72639d5f45961`。使用 macOS ARM64、Rust stable 1.101.0 和同一本机 Docker Engine。

两个专属容器使用缓存的 Linux ARM64 Alpine 3.20 镜像，均无网络。镜像 ID 为 `sha256:d9e853e87e55526f6b2917df91a2115c36dd7c696a35be12163d44e6e2a4b6bc`。私有只读代理只允许这两个容器的请求。

GPUI 离屏先显示 A 的首个样本。代理挂起 A 的第二次真实指标响应。换选 B 后，A 的样本、历史和 CPU 基准清空。B 未自动采样。测试手动开始 B，核对样本身份，停止后再次启动，再关闭视图。代理观察到 A 请求取消，未发送挂起响应。旧回调隔离另由既有受控测试验证。

归档首轮 Rust 测试实际通过，协调程序因 `--nocapture` 输出行格式误报失败。修正精确测试名和统计解析后，归档复跑 1/1 通过，耗时 0.26 秒。专属资源已清理。

主工作区精确测试 1/1 通过，耗时 0.29 秒。代理记录 A 请求 2 次，其中 1 次挂起后取消，挂起的响应未发送。B 请求 2 次。活动读取、事件流、过期和拒绝计数均为 0。视图读取已释放，专属容器和私有目录已清理。诊断保存在 `target/stats-switch-evidence/`。

容器工具包 185 项通过、0 项失败、16 项忽略。离线 Python 代理测试 2 项通过。格式、尺寸和日志检查、全目标检查、严格 Clippy 与锁定构建通过。全仓 `cargo test-all` 共 127 组，3,490 项通过、0 项失败、89 项忽略。真实专项 1 项和离线 Python 代理 2 项均单独执行。

#### 复现条件与命令

使用本机 Docker Unix socket 和缓存镜像。脚本核对本轮专属容器和私有代理身份，运行精确测试后清理资源。见[双容器实验脚本](lab/run-stats-switch.py)。

```sh
rustup run stable rustc -Vv
python3 -B docs/testing/2026-12-29-container-workbench/lab/test_stats_switch_proxy.py
python3 -B docs/testing/2026-12-29-container-workbench/lab/run-stats-switch.py \
  --target-dir "$(pwd -P)/target/stats-switch-build"
```

本项覆盖同一引擎的两个容器。独立引擎的后续结果见[任务 08 第十三项](#双引擎事件与请求隔离任务-08-第十三项)。原生窗口、实际键鼠和跨平台验收仍待完成。

### 原生指标采样与退出（任务 09 第五项）

本项与[任务 08 第九项](#原生窗口状态与代理断线恢复任务-08-第九项)使用同一会话。正式 Debug 候选为 `8f8bd0d7`。环境为 macOS 27.2.1 ARM64、Rust stable 1.101.0 和 Docker Desktop Engine 29.10.1 linux/ARM64。独立签名包通过启动包装器限定隔离数据目录和只读代理。原生窗口为 1440×922，使用浅色主题。通过辅助功能接口和模拟点击操作。

先在专属容器详情点击刷新指标，再开启每 5 秒持续采样。采样期间单次刷新按钮禁用。界面显示五条带时间的样本，首个 CPU 值未知，后续显示百分比。内存显示 MiB/GiB。容器无网络，收发值均为未知。样本间隔约 5 秒，仅为本轮观测。

停止采样后观察 26.1 秒，代理的指标请求数保持 5 次。代理断线后，旧指标标为过期，相关操作禁用。任务 08 的自动重连完成后，旧指标仍标为过期。手动点击重试并成功读取后，提示消失。再次启动持续采样并退出本轮应用后，指标请求总数为 7。随后观察 6 秒，未追加请求，活动流为 0。

窗口和进程已退出。专属容器、网络、卷、代理、私有数据目录和应用包均已清理。本轮只覆盖同一引擎下一个容器的启动、停止、过期重试和退出。原生换选、隐藏、物理键鼠、输入法和跨平台仍待验收。

### 双网卡实际收发（任务 09 第六项）

基线为 `37c20525`，最终测试源码树为 `7d1f45d9750e9c34c5d33983bcdf5671e52b5d07`。使用 macOS ARM64、Rust stable 1.101.0 和 Docker Desktop Engine 29.10.1 Linux ARM64。缓存 `alpine:3.20` 镜像 ID 为 `sha256:d9e853e87e55526f6b2917df91a2115c36dd7c696a35be12163d44e6e2a4b6bc`。

三个专属容器中，目标连接两张 Docker 内部桥接网络（`internal: true`），两个对端各连接一张。容器无宿主端口、挂载或特权。测试通过内网传输有限的 HTTP 合成数据。独立读取先确认两张网卡的接收与发送计数分别增加。

GPUI 离屏视图点击单次刷新。只读代理按完整 ID 转发一次真实指标响应，并记录该响应的时间和各网卡计数。视图模型核对同一 ID、解析后的时间及两个方向的精确字节总数。测试检查指标面板可见，生产格式文本包含网络接收、发送标签和字节单位。

主仓第一阶段 `eth0` 的 RX/TX 增加 132714/1624 字节，`eth1` 增加 130/0 字节。第二阶段 `eth1` 增加 132594/1558 字节，`eth0` 增加 0/0 字节。两阶段合计增加 RX 265438 字节、TX 3182 字节。

同一指标响应的读取时间为 `2026-12-30T12:46:30.832590554Z`。主仓 `eth0` 为 RX 266170、TX 3308 字节，`eth1` 为 RX 266368、TX 3506 字节。接收合计 532538 字节，发送合计 6814 字节。生产格式函数输出已核对为网络接收 520.1 KiB、网络发送 6.7 KiB。归档该响应的 RX 为 532038、TX 为 6400 字节。各轮数值仅表示当次累计计数。

归档精确测试 1/1 通过，耗时 0.13 秒。主仓精确测试 1/1 通过，耗时 0.12 秒。主仓代理记录列表、详情、指标和订阅各 1 次，活动流和拒绝均为 0。两个会话的待处理读取归零。专属容器、网络、卷和私有目录均已清理。

容器工具库常规测试 185 项通过、0 项失败、18 项忽略。驱动指标映射 7 项通过，实验 Python 测试 38 项通过。格式、尺寸和日志检查、全目标检查、严格 Clippy 和锁定构建均通过。全仓 `cargo test-all` 共 131 组，3,495 项通过、0 项失败、101 项默认忽略。新增真实测试单独运行。构建仍有 Apple `__eh_frame` 和 block v0.1.6 的既有提示。

准备阶段发现缓存 Alpine 没有 `httpd`，两个对端曾重启。脚本改用镜像自带的 `nc`，继续核对专属成员身份。首次 GPUI 通过后，代理活动流归零检查曾遇到退出时序差异。脚本随后增加有界等待。

#### 复现命令

使用本机 Docker Desktop 的 ARM64 引擎和已缓存镜像。协调程序核对专属项目、网卡归属和容器身份，执行后清理本轮资源。精确测试名为 `view::stats_live_tests::network_stats_live_tests::real_multinetwork_stats_match_same_response`。

```sh
rustup run stable rustc -Vv
python3 -B docs/testing/2026-12-29-container-workbench/lab/run-network-stats.py \
  --target-dir "$PWD/target"
```

本项只验证同一 Engine 上的双内网接口和离屏单次采样。原生双网卡场景、其他平台和其他网络配置仍待验收。

### 容器重启后的指标基准（任务 09 第七项）

本项使用[任务 08 第十一项](#容器重启回读与指标失效任务-08-第十一项)的同一专属容器和真实事件。测试先建立单次和持续采样基准，再由 Docker CLI 重启容器。详情回读确认启动时间变化后，旧样本标为过期，原采样停止，旧趋势和 CPU 基准清空。等待期间不再发出旧采样请求。

手动开始新采样后，首个新进程样本的 CPU 未知。第二个相邻样本计算 CPU 使用率，趋势只包含新进程的两份样本。此项不证明 Engine 进程重启或两个实体引擎间切换。

最终树测试在重启后观察 6 秒，未增加指标请求。两次新采样间隔至少 1.1 秒。首个 CPU 未知，第二个为有限非负值。既有[同引擎双容器换选](#双容器指标切换任务-09-第四项)复跑通过 1/1，耗时 0.29 秒。A 请求 2 次，其中取消 1 次。B 请求 2 次。隔离资源和会话均已清理。

#### 复现命令

使用本机 Docker Desktop 的 ARM64 引擎和已缓存的 Alpine 镜像。脚本核对专属 C0 项目和容器身份，只重启该容器，随后清理本轮资源。精确测试名为 `view::stats_live_tests::restart_tests::real_restart_invalidates_previous_process_stats`。

```sh
rustup run stable rustc -Vv
python3 -B docs/testing/2026-12-29-container-workbench/lab/run-stats-restart.py \
  --target-dir "$PWD/target"
python3 -B docs/testing/2026-12-29-container-workbench/lab/run-stats-switch.py \
  --target-dir "$PWD/target"
```

### 指标响应身份核对（任务 09 第八项）

基线 `45c0439328a67ea6ba765645bce0d7411058f649`。原驱动直接把请求的 ID 写入样本，导致视图无法识别响应中另一个容器的指标。私有 Unix socket 测试依次请求 A 和 B，服务两次均返回 A 的完整 ID。修复前第二次请求未按预期拒绝；修复后首次读取成功，第二次返回不可自动重试的协议错误，错误信息不含容器 ID。

工作台以 64 位十六进制容器 ID 请求指标。响应明确提供 ID 时，驱动在提取 CPU、内存和网络数据前核对是否一致。旧响应省略 ID 时仍按原逻辑读取，不能据此证明响应身份。名称和短 ID 请求仍由引擎解析，不按完整 ID 比较。

在 macOS ARM64、Rust 1.101.0 上运行：

```sh
cargo test --locked --offline -p operlith-infra-container-docker
```

驱动 86 项通过，6 项忽略。另用 Docker Desktop 的 Engine 29.10.1 创建两个无网络、只读根文件系统的临时 Alpine 3.22 容器，不挂载宿主目录。直接读取两份单次指标响应，确认各自的 `id` 与完整容器 ID 一致。通过实际驱动 `container_stats_sample` 按 A、B、A 顺序读取，三次均核对容器 ID、采样时间和内存用量。已清理专属容器并按测试标签核对无残留。真实引擎只验证正常响应，错误响应由测试服务生成。未验证原生窗口换选、其他平台或其他引擎。

### 代理输出队列溢出（任务 08 第十六项）

2027-01-01，产品基线 `f5999edf6923f662d598e6aa79c3da42755e5cb5`，macOS 27.2.1 ARM64、Rust 1.101.0、Docker Desktop Engine 29.10.1。按[断连实验](lab/01-event-recovery.md)核对本机端点及 Alpine 3.20 镜像。不要预先启动容器。确认无同名项目后，从仓库根目录运行：

```sh
lab=docs/testing/2026-12-29-container-workbench/lab
(cd "$lab" && python3 -B -m unittest discover -p 'test_*proxy.py')
python3 -B "$lab/run-event-replay.py" --overflow --target-dir "$PWD/target"
python3 -B "$lab/run-event-replay.py" --target-dir "$PWD/target"
```

代理暂存专属容器的真实恢复事件。第 4 次列表请求持有暂停快照时，在写入 Unix 套接字前，用捕获的暂停和恢复帧循环填充单帧队列。每轮先放入暂停帧，再尝试放入恢复帧，最后取出幸存帧。仅队列实际报告已满时计入溢出。共发送 20,000 条暂停提示，丢弃 20,000 条恢复提示。核对 `overflow_sent` 和 `overflow_dropped`，不以普通转发的 `dropped` 或应用合并次数代替。

代理测试 39 项通过。溢出模式和原始逆序重放各通过 1 项。溢出模式只有一个订阅。释放旧快照后，离屏视图仅追加第 5 次列表请求，等待运行状态耗时 420 毫秒。完整容器 ID 与独立 Docker inspect 核对一致，容器未重启且未暂停。关闭后活动流归零，专属容器与临时代理目录已清理。该时间是单次测试等待值，不是性能基准。

本次仅验证代理输出队列与容器列表，不证明 Docker 内部、内核套接字或其他资源在溢出后恢复。未做原生窗口验收。

### 后续范围

任务 07 的队列、退出、脱敏和窗口预算已通过本机专项验证，复制与导出通过代码、离屏交互及隔离文件测试。任务 08 的容器列表和四类资源详情已通过本机专项验证。独立引擎隔离和真实详情授权分别见[第十三项](#双引擎事件与请求隔离任务-08-第十三项)和[第十五项](#真实详情授权变化任务-08-第十五项)。基于认证身份的端点验证归任务 30。

事件集合、刷新与恢复的 9 项定向测试均通过。第十二项验证应用层合并和一次补读。第十六项的初次验证仅覆盖容器列表，扩展复验见下文。

截至 2027-01-02，按故障类型区分任务 08 的补充结果。以下均为离屏验证，不是原生窗口验收。

| 场景 | 已验证范围 | 未覆盖范围 |
| --- | --- | --- |
| [容器列表返回 HTTP 599](https://github.com/bruceblink/Operlith/pull/155) | 事件订阅仍在运行。自动恢复和手动重试分别核对容器标识与独立查询的暂停状态。 | 事件流本身报错。 |
| 镜像、网络和卷列表分别返回 HTTP 599 | Docker Engine 29.10.1 专属 C0 资源。单一订阅保留，旧行仍在，过期详情不可读取。解除故障后自动恢复分别为 719、747、770 毫秒；另一次手动重试分别为 65、82、70 毫秒。独立核对专属容器关联资源。 | 单次等待值不是性能基准，不是同一故障下的四类全量核对。 |
| [切换端点后返回同一标识的旧详情](https://github.com/bruceblink/Operlith/pull/157) | 合成的迟到成功不能覆盖新详情，迟到错误不能清除新详情。 | 真实双端点的同标识回调交错。 |
| 断线后恢复镜像、网络和卷 | 分别验证[自动恢复](https://github.com/bruceblink/Operlith/pull/158)和[手动重试](https://github.com/bruceblink/Operlith/pull/159)。列表和详情恢复后，独立查询专属容器，核对其关联资源。 | 未逐项比对引擎内全部对象及状态。 |

2027-01-02 在 macOS 的 desktop-linux 专属合成容器上，使用 GPUI 离屏测试和只读事件代理。初次在订阅建立时立即丢弃暂停事件，410 毫秒即发生启动补读，不能作为周期恢复证据。修正测试时序，先完成补读，再暂停专属容器。两个场景均丢弃一次事件、转发零次、保持同一次订阅，独立检查确认容器已暂停而详情仍显示运行中。

- `periodic_readback_after_missing_event`：不点击刷新，列表和选中详情从请求 4 更新至 6，故障至恢复 30.216 秒。
- `manual_readback_after_missing_event`：另起隔离环境手动刷新，请求 4 至 6，故障至恢复 164 毫秒。
- 分别在同一次故障后导航至镜像、网络、卷并核对其与独立容器 inspect 的关联。含导航分别用时 30.521 秒与 470 毫秒。这三类不是后台主动刷新。两次实验专属资源均已清理，未验证真实桌面交互。

2027-01-02 在[代理短写修复](https://github.com/bruceblink/Operlith/commit/2092cd926ecb1f3939f2acdbd960736345c84d35)后，按[专属资源实验步骤](lab/02-resource-details.md#代理队列溢出后自动补读)分别复验。每组代理单帧队列丢弃 20,000 条恢复提示，均只有一次订阅。

- `overflow_resource_readback`：自动补读，容器请求代次从 4 到 8。含关联资源核对共 3.850 秒，视图和会话释放耗时 49 毫秒。
- `overflow_manual_retry`：首次补读返回 HTTP 599，旧暂停行保留并标记过期，旧详情不可用。手动刷新后从请求 7 到 9，容器在 63.435 毫秒后恢复。从注入故障到完成四类核对共 3.885 秒，释放耗时 51 毫秒。

两组均先确认容器列表与选中详情恢复为运行中，再通过导航读取关联镜像、网络和卷，与独立容器 inspect 核对。以上为本机离屏单次观测，不是四类资源同时后台刷新，也不代表底层传输已溢出。

下一步分别补底层传输缓冲溢出和事件流未知错误。在隔离环境对同一故障后的四类资源做完整回读，分别记录自动恢复和手动重试。不得把不同场景的单项结果拼成一次完整验收。任务 08 保持未完成。

任务 08 和 09 已分别完成上述有限范围的原生窗口复验。任务 07 的原生窗口、任务 08 和 09 的其他原生场景及跨平台验收仍待完成。任务 09 的持续采样已通过本机专项验证。各节点的直接前置和验收条件见[主计划任务节点表](../../01-development-plan.md#任务节点表)。本记录保留候选和实际验收证据。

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
