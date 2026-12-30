# 容器详情权限拒绝复验

本实验只用于 macOS ARM64 的本机 Docker Desktop。真实 Engine 提供专属容器的列表、详情、指标和事件。只读代理仅对该容器的详情请求返回 HTTP 403。实验不改变 Engine 权限，也不能证明真实授权策略发生变化。

## 准备

按 [C0 准备专用服务](../../2026-12-29-container-c0/lab/stream-test.md#准备专用服务)新建容器。按 [事件恢复复验](01-event-recovery.md#准备)核对本机上下文、完整 ID、名称和三项标签，创建私有目录 `RUN_DIR`。保留 `STREAM_ID`、`REPO_DIR` 和 `PROXY_LAB`。任何身份不符时停止。不要复用已有容器。

在第一终端启动代理并保持运行。

```zsh
python3 -B "$PROXY_LAB/detail_auth_proxy.py" "$RUN_DIR" "$STREAM_ID"
```

## 运行

在第二终端核对并输入本轮路径和完整 ID。测试先读取已授权详情与指标，再暂停专属容器。等待事件驱动的列表与详情回读完成，并核对指标仍存在。随后开启详情拒绝模式并恢复容器运行。事件触发的详情回读收到 403 后，列表应保留该行，详情和指标应清空。恢复代理后，测试点击同一行重新读取。测试关闭视图并检查待处理读取和活动流归零。

```zsh
read "REPO_DIR?请输入仓库绝对路径 "
read "RUN_DIR?请输入本轮私有目录 "
read "STREAM_ID?请输入本轮完整容器 ID "
TMP_ROOT=$(cd /tmp && pwd -P)
[[ -f "$REPO_DIR/Cargo.toml" && "${RUN_DIR:h}" == "$TMP_ROOT" && "${RUN_DIR:t}" == operlith-c2-events.* ]] || exit 1
[[ ${#STREAM_ID} -eq 64 && "$STREAM_ID" != *[!0-9a-f]* ]] || exit 1
cd "$REPO_DIR" || exit 1
rustup run stable rustc -Vv
cargo +stable test --offline --locked -p operlith-tool-container --lib --no-run || exit 1
DOCKER_HOST="unix://$RUN_DIR/engine.sock" OPERLITH_TEST_STREAM_ID="$STREAM_ID" \
  cargo +stable test --offline --locked -p operlith-tool-container --lib \
  view::detail_auth_live_tests::real_detail_denial_clears_metrics_and_allows_manual_retry \
  -- --ignored --exact --nocapture --test-threads=1
TEST_EXIT=$?
print -r -- "测试退出码=$TEST_EXIT"
```

要求精确运行 1 项且通过。核对列表与详情计数增加、拒绝计数为 1、指标请求为 1。拒绝后不得自动重读详情。模式应恢复为 `online`，活动流应为 0。零测试不能算通过。

## 清理

测试失败时先确认测试进程已退出。按 [事件恢复复验清理](01-event-recovery.md#清理)核对专属容器身份并恢复暂停状态。停止第一终端代理后，按该节清理专属服务和私有目录。身份或文件清单不符时停止清理。
