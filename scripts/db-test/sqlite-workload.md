# SQLite 固定负载

本负载只创建本机合成数据，不连接网络。生成器接受新的绝对文件路径，父目录必须已存在。已有文件和符号链接均不能覆盖。数据库须放在仓库外。生成失败时，生成器保留可能已创建的文件，供检查后清理。

## 生成和核验

在项目根目录运行以下命令。macOS 的 `/tmp` 可能解析为 `/private/tmp`，连接时使用生成器打印的路径。

```sh
workload_dir=$(mktemp -d /tmp/operlith-sqlite-workload.XXXXXX)
python3 scripts/db-test/sqlite_workload.py generate --size 10000 --path "$workload_dir/10k.sqlite3"
python3 scripts/db-test/sqlite_workload.py generate --size 100000 --path "$workload_dir/100k.sqlite3"
python3 scripts/db-test/sqlite_workload.py verify --path "$workload_dir/10k.sqlite3"
python3 scripts/db-test/sqlite_workload.py verify --path "$workload_dir/100k.sqlite3"
OPERLITH_SQLITE_WORKLOAD_10K="$workload_dir/10k.sqlite3" \
OPERLITH_SQLITE_WORKLOAD_100K="$workload_dir/100k.sqlite3" \
  cargo +1.100.1 test --locked -p operlith-infra-sqlite --test sqlite_workload -- --ignored --nocapture
python3 scripts/db-test/sqlite_workload.py queries
```

`workload` 包含 22 列。`id` 从 1 连续递增，`external_id` 随 `id` 固定生成。`long_text` 包含重复的合成中文文本。`workload_meta` 记录版本、行数和按列序计算的逻辑 SHA-256。核验会读取全部记录，检查列名、索引、行数和摘要，并执行两页查询。文件布局可能随 SQLite 版本变化，比较逻辑摘要即可。

| 行数 | 逻辑 SHA-256 |
| --- | --- |
| 10000 | `b87d35f2fcc4c7d794a6f9bf275109e09956c18f5c22aaf6236d41c66465efa3` |
| 100000 | `2fae7e69bd599c1853b984d0a0b22e47b18b0f9b78651d8a56624726a1ae594c` |

显式启用的集成测试使用仓库的 SQLite 驱动。两个环境变量必须指向不同的现有数据库。测试检查合成负载版本、摘要标识和行数，启用只读语句检查，再核对两页记录、字节预算截断和后续查询。完整记录摘要由前面的 `verify` 命令核验。

## 原生窗口复验

1. 在项目根目录运行 `cargo run --locked -p operlith-bin --example ui-preview -- sqlite-designer light 1280 800 --compact-window`。
2. 在数据工作区新建 SQLite 连接。文件路径填写生成器打印的绝对路径。分别检查两种规模。
3. 在查询窗口执行 `SELECT * FROM workload ORDER BY id;`。保持 SQL 不含 `LIMIT`，以启用客户端分页。切换下一页、返回上一页，核对 `id`。调整每页行数，观察长文本和宽表的显示。
4. 执行 `SELECT id, external_id, label, long_text FROM workload ORDER BY id;`，核对中文内容。页面中的长文本可按需展开。
5. 从 `queries` 输出复制慢查询。查询运行时点击取消，随后执行 `SELECT 42;`。记录驱动取消结果、下一条查询完成时间和窗口状态。

慢查询对前 10000 行执行有限的交叉连接，最多计算 1 亿组记录。两个规模使用相同查询。`verify` 使用 Python 自带的 SQLite 在运行期间调用 `interrupt()`，再在同一连接执行 `SELECT 42`。这项结果只证明原生 SQLite 中断和连接复用。

Operlith 的 SQLite 驱动使用连接上的进度处理器取消查询。`cargo test --locked -p operlith-infra-sqlite --test query_cancellation -- --test-threads=1` 使用真实驱动核对执行中取消、同一物理连接的后续查询、排队任务丢弃和事务回滚。

Mac ARM64 实窗已用 100k 数据核对取消反馈和后续 `SELECT 42`。界面区分已请求取消与客户端停止等待，日志确认查询中断。临时会话表的写入 17 经回滚后无记录，写入 29 经提交后回读为 1 行且值为 29。截图位于 `target/p4-acceptance/after-cancel-current.png`、`tx-pending.png`、`tx-rolled-back.png` 和 `tx-committed.png`。

手动事务中的查询和分页统计没有独立取消句柄。Mac 实窗使用 100k 数据核对任务运行时禁止提交和回滚，完成后可回滚。真正中断手动事务查询仍不支持。截图位于 `target/p4-acceptance/transaction-final-running.png`、`transaction-final-readback.png` 和 `transaction-final-ready.png`。

列筛选输入 `label,status`，在 `WHERE` 后输入 `id <= 3` 并按回车，应显示 2 列 3 行。分别清空两个输入后，应恢复当前用例的分页结果。10k 用例恢复 10k 行，100k 用例恢复 100k 行。明暗主题和编辑器开关下，提示文字应与输入文字左对齐。
