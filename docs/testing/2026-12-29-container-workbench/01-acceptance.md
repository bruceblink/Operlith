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

基线为 `dfacd0cf` 加本项变更。最终候选已通过本地复跑，复跑前后源码散列一致。网络映射回退时保留已验收的连接状态修复。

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

### 后续范围

- 下一项分开连接草稿与已连接配置，核对地址修改失败、同名配置及旧会话结果隔离。
- 列表、详情、日志和指标分别管理请求代次。验证 100 次受控切换和迟到结果。
- 分页验证 101 项分两页、稳定排序、扫描截断和无匹配提示。
- 记录客户端复用、取消和退出时间，再决定是否调整运行期。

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
