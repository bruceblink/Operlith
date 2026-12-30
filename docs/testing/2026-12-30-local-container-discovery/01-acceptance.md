# 本机容器环境零配置发现与高级连接设置验收

2026-12-30。基线 [3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe](https://github.com/bruceblink/Operlith/commit/3e2d0f988eb3785a8640bf1e692eaf8c0d2ad8fe)。本项来自用户明确的日常使用需求：进入容器管理即可发现本机运行环境，不应要求了解 Docker 服务地址。保持现有任务 08、30、只读约束和独立产品维护定位；本项不修改计划提案或放宽其验收。同步后继纯文档主线 [fabc4d8e0dac9d467e5298bbdd320436ad6bf607](https://github.com/bruceblink/Operlith/commit/fabc4d8e0dac9d467e5298bbdd320436ad6bf607) 的产品维护规划，保持源代码不变、独立提交本项。

## 行为与范围

- 初次进入时后台解析本机明确的 Docker 环境或平台候选；真实 Docker API 版本和信息读取成功后才登记可用候选。选定后仍由正常资源读取确认当前连接。
- 只有唯一候选或明确且可用的本机默认目标时自动选择。多个不同候选且无明确默认时以环境名称选择，重新检测不替换已采用的端点。没有可读环境时提示启动、检查权限或重新检测。
- Docker Desktop macOS 用户 socket（`~/.docker/run/docker.sock`）不依赖可选的系统别名。Linux 候选包括 Desktop 用户 socket、用户运行目录下的 rootless Engine socket 与系统 socket；Windows 候选为本机 named pipe。仅扫描有限既定地址，以及当前进程明确的本机 `DOCKER_HOST` 或 Docker CLI context 的本机地址；不枚举任意路径或自动连接 SSH、TCP、HTTPS 远程服务。明确的本机环境变量失败时不偷偷换到另一 Engine。
- 同一个 Unix socket 的直接路径和别名按实际设备/文件身份合并。不同 Unix socket 不因同品牌、版本或名称合并。Windows pipe 按本机地址归一，跨 pipe 的实际同 Engine 身份仍待原生验证。
- CLI metadata 读取没有远程探测，超时 1 秒，输出限额 4096 字节；CLI 不存在时继续既定平台候选。至多六个候选，每个 API 探测超时 2 秒。取消在 CLI 等待或 API 请求期间检查；旧发现结果不得修改新端点或平台。未启动、不存在、读取权限拒绝分别处理，无法识别的访问错误按暂不可用处理。
- 不申请提升权限、不修改 socket 权限、不开放 Docker TCP API、不安装或启动运行环境。默认只读。高级设置在宽屏和窄屏均折叠；显式展开时保留地址、测试和采用流程，尤其远程 SSH/TLS。已采用目标不会被后台发现替换。
- 本项以现有 Docker Engine / Docker Desktop 只读能力为范围。其他 Docker 兼容运行环境（包含 Podman、WSL 等）需按任务 30 的真实接口、平台及权限单独验证，不宣称本次全面支持。

参考官方材料：[Docker Context](https://docs.docker.com/engine/manage-resources/contexts/)、[Docker Desktop Mac 权限与可选 Socket 别名](https://docs.docker.com/desktop/setup/install/mac-permission-requirements/#installing-symlinks)、[Docker Desktop 本机连接](https://docs.docker.com/desktop/troubleshoot-and-support/faqs/general)、[Docker Rootless](https://docs.docker.com/engine/security/rootless/tips/#daemon)。

## 实际测试证据

本机 Mac ARM64，Rust 1.101.0，真实 Docker Engine 29.10.1。系统 socket 与 Docker Desktop 用户 socket 通过文件身份核对为同一真实 socket。

- 使用两个独立私有 Unix socket，运行真实 Docker HTTP 客户端握手的合成服务。不同目标保留两个选择，别名去重，实际 HTTP 403 拒绝、已停止及不存在候选不标为可用；远程 URI 不进入候选集合。单独检查提前取消和真实 IO 权限错误分类。
- GPUI 离屏交互：没有可用环境时无默认资源查询；重新检测成功后自动采用唯一环境并从当前目标读取概览；多个环境必须选择；重新检测不改变已采用目标，旧候选按钮的代次不能选择新候选，之后可以显式选择另一个环境。切换 Kubernetes 期间的迟到发现不能导致 Docker 连接。1024 与 360 宽度均核验高级控件默认隐藏、展开和收起；原草稿代次、采用、权限及其它行为断言保留。
- 实际独立运行用户 socket 探测，只输入 per-user socket 候选，不读取系统别名、不调用 Docker CLI。真实 API 握手成功；没有删除或修改本机现有别名。
- 实际离屏首屏以清除 `DOCKER_HOST` 与 `DOCKER_CONTEXT`、`PATH=/usr/bin:/bin`（已核验其中没有 Docker CLI）的方式运行。自动识别真实 Docker Desktop 并读取概览，不展示地址、测试/采用控件，不产生别名重复选择项。再保留正常 CLI PATH、仍清除两项环境变量复跑同一指定测试，真实当前 context 发现也通过。另复跑真实专属数据卷事件与列表回读、会话关闭及清理。
- 首轮容器包回归有 3 项旧测试因直接寻找已默认隐藏的高级控件失败；改为先实际点击高级设置，再执行原有测试与采用断言，不放宽旧行为要求。新增 IO 权限分类测试发现 Bollard 的直接 IOError 未必通过 source 暴露原始 IO 错误；补齐直接类别匹配后原断言通过。
- 不把上述离屏窗口或独立用户 socket 探测等同于 Finder 原生实窗、系统别名真实不存在的整套安装环境，或 Windows/Linux 真实运行环境验收。不把事件流的真实断线恢复、任务 08 详情回读或任务 30 标为完成。

## 可复现命令

在项目根目录运行：

```sh
cargo test --locked -p operlith-infra-container-docker --lib local_discovery -- --test-threads=1
cargo test --locked -p operlith-tool-container --lib local_discovery -- --test-threads=1
cargo test --locked -p operlith-infra-container-docker --lib local_discovery::socket_tests::real_per_user_socket_without_system_alias_or_cli_candidate -- --ignored --exact --nocapture
cargo test --locked -p operlith-tool-container --lib local_discovery_real_docker_desktop_without_shell_host --no-run
```

以上 `--no-run` 输出实际测试二进制路径；对该路径执行下列命令，使用本机授权 Docker Desktop。不得修改系统 socket 或启动用户未授权服务。

```sh
env -u DOCKER_HOST -u DOCKER_CONTEXT PATH=/usr/bin:/bin OPERLITH_TEST_LOCAL_DISCOVERY=1 "$TEST_BINARY" view::live_connection_tests::event_refresh_tests::local_discovery_real_docker_desktop_without_shell_host --ignored --exact --nocapture
```

最终 Mac 本机常规全仓测试实际 122 组，3449 项通过、0 项失败、54 项忽略；容器工具 162 项通过、0 项失败、6 项忽略。新增十项普通确定性/真实离屏回归，另有真实用户 socket、无 CLI PATH 首屏、正常 CLI PATH 首屏及实际专用卷事件回归四次指定执行，均通过且不重复计入常规统计。格式、全目标编译、严格 Clippy、正式入口构建、源码尺寸、日志规范、7 项开发计划检查实际通过，保留既有 Apple linker 和第三方 block 兼容性警告。忽略项不作为通过。
