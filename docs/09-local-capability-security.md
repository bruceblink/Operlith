# Operlith 本地能力安全规范与证据边界

本规范说明本地能力的权限、执行和回收要求。研发顺序及当前状态见[主线设计与开发计划](01-development-plan.md#本地能力与安全)。外部客户端须经本地授权。

产品收敛提案：本规范作为条件性安全边界保留，不再主动排期 J 系列通用 Worker、外部入口或 Agent/MCP 平台。未来仅针对明确需求独立评审有限资源访问，所有未验收生产接口保持关闭。既有安全证据不删除、既有保护不减弱。参见 [维护规划](13-product-maintenance-roadmap.md)。

## 权限、资源、执行和结果

- 默认拒绝 AI 接入和出站；能力、具体资源 ID、资源代次、调用者、期限、效果、输出预算与取消均须显式绑定。重新配置、撤销或身份变化使旧授权失效。外部批准不得扩大本地许可；连接凭据只交给必要的本地执行器。结果、日志与审计不返回秘密，不执行结果中的外部指令。
- 本地独立安装、运行和退出。不允许 UI、CLI、IPC 或 MCP 绕过能力授权；不允许任意路径、任意命令、任意 SQL 或越权资源。数据出站独立授权。AI 读取与人类交互使用共享领域语义和独立会话/配额；危险写入需要明确对象、差异、审批及回读。真实数据库使用最小权限账号；SQL 关键词不构成安全边界。
- 先实现无 GUI 只读能力合成及真实隔离试验；唯一存储 owner、身份/ACL、崩溃恢复、真实数据回读证明后才使用正常用户存储。Unix peer credential、Windows 命名管道 ACL 与其他平台机制分别核验；禁止第二进程直接打开现有 Redb 会话或复制凭据。
- 生产执行须可信安装字节和版本锚定、实际封存/验证、原始句柄与唯一 owner、真实进程作用域和持续保管、闭集文件描述符。预算超限、授权拒绝、启动/取消/完成竞态、父进程/保管失效均须验证。只有实际 wait、完整受控后代退出、流关闭及资源核验后才能报告回收成功；未知状态失败关闭、保留归属、拒绝自动接管或恢复授权。
- 跨平台摘要源不等于跨平台受控 Worker。Linux、macOS、Windows 只能报告已验证的实际 ISA/OS/权限/机制；未支持机制保持关闭，不回退到不安全的普通路径执行。
- 受控桌面操作须先验证结构化接口的适用范围和独立安全要求。用户接管、锁屏、撤销或窗口身份变化后停止输入。不得用视觉自动化绕过权限。

## J1-A 确切证据与未验收条件

- [采样入口](../crates/operlith-infra-system/src/summary.rs)和[受控调用](../crates/operlith-infra-system/src/summary/invocation.rs)提供三平台 CPU/内存摘要源和 Linux 执行实验。各平台生产授权及取消回收仍需验证。
- [Worker 镜像](../crates/operlith-infra-system/src/summary/worker_image.rs)及[固定样本测试](../crates/operlith-infra-system/src/summary/invocation/custodied/tests/atomic/real_sample.rs)曾在提交 `3a61502a0062e8b10b8488ecba952992d5202db0` 验证密封样本的字节摘要和篡改拒绝。该证据不覆盖生产安装身份或信任根。
- [受控子进程实验](../crates/operlith-infra-system/src/summary/invocation/custodied.rs)与[作用域保管](../crates/operlith-infra-system/src/summary/scope_recovery/kernel/custody.rs)覆盖固定子进程、句柄、双流结束和故障恢复。[Linux cgroup 实验](testing/2026-12-19-cgroup-tree-lab/RESEARCH.md)记录独立测试环境。上述证据不能证明生产路径持续隔离和完整后代回收。

## 生产执行验收条件

以下条件须在开放生产执行前验证。任务顺序见[主线设计与开发计划](01-development-plan.md#本地能力与安全)。

1. 专用 Worker 签名清单与发布身份；不能用 Operlith App 或测试 harness 的摘要冒充 Worker 信任根。密钥保管/轮换/撤销、防回滚持久化、更新后的身份验证仍待定义。
2. Linux 固定受控能力缺少 sealed memfd、procfs、pidfd 或隔离能力时拒绝执行。Windows 和 macOS 的机制须分别验证。
3. 建议短生命周期唯一 custodian 独占实际 wait/reaper，guardian 观察与 fence；失效时 Unknown 并拒绝新授权。自动接管需独立决策，原身份和真正回收不能重建或推断。
4. 实际安装文件启动、原句柄移交、exec FD 清单、连续所有权、取消与完成竞态及完整后代和管道回收尚未通过生产路径验收。验证完成前，相关真实能力保持关闭。

开放能力前须验证 Schema、身份、版本、资源范围、限额、审计、审批、撤销、幂等和崩溃恢复。
