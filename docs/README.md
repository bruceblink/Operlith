# Operlith 文档索引

[主线设计与开发计划](01-development-plan.md)按[单工具打磨计划](01-development-plan.md#单工具打磨计划)明确个人场景与验收顺序，维护唯一任务表、状态、产品设计、UI 与性能验收要求。[开发任务依赖总图](diagrams/01-development-plan.svg)展示任务的直接前置和汇合关系。任务编号、顺序与状态以主计划为准。

远程监控：先看[任务 20 的实施顺序](01-development-plan.md#远程主机监控与受控披露)，再核对[采集与指标定义](02-architecture.md#远程主机观测)和[观测摘要的披露边界](09-local-capability-security.md#观测摘要的披露边界)。

## 技术文档

| 文档 | 用途 |
|---|---|
| [主线设计与开发计划](01-development-plan.md) | 产品定位、设计语言、开发阶段与验收 |
| [架构说明](02-architecture.md) | 分层、组件和依赖方向 |
| [开发入门指南](03-development-guide.md) | 开发环境、命令、本地服务与文档维护 |
| [静态插件接口与开发手册](05-plugin-development-guide.md) | 插件接口、生命周期、权限与测试 |
| [桌面端构建与发布](06-desktop-release.md) | 版本准备、打包、签名、发布与验收 |
| [Kafka 工作台说明](07-kafka-workbench.md) | 工作台、传输、指标与测试 |
| [本地能力安全规范](09-local-capability-security.md) | 资源授权、进程管理、回收与安全验收 |
| [数据库工作台产品设计与验收范围](10-database-workbench-product-design.md) | SQLly 对照、工作流、功能取舍、界面设计及验收范围 |
| [容器工作台设计](11-container-workbench-design.md) | 容器架构、风险、设计范围、验收条件和回退 |
| [容器交互规格](12-container-interactions.md) | 布局、状态、操作和交互验收 |
| [Git 多仓库工作区设计](14-git-multi-repo-workspace.md) | 任务 37 之后的仓库发现、总览、跨仓检索与单仓操作 |

专项设计只说明功能边界和验收方法。[产品维护范围](01-development-plan.md#产品维护范围)和任务节点表共同约束开发，不另设排期。

## 测试记录

本节只保存对应版本的结果与复现方法。旧报告中的开发建议、阶段编号和下一步不再排期，不据此恢复已停用的功能。

[工作台历史验收证据](testing/2026-12-29-workbench/01-workbench-evidence.md)保存原 P0 至 P5 的候选、环境和历史结果。专项设计说明功能与边界，验收记录保存候选和实际证据。后续排期在主计划更新。

[数据路径增量验收](testing/2026-12-29-workbench/02-domain-verification.md)记录任务 10–13、20–27 的专项证据与未验收范围。

[本机容器环境发现](testing/2026-12-30-local-container-discovery/01-acceptance.md)记录只读检测、环境选择和高级设置的验收范围。

[UI 集成测试报告](testing/2026-10-06-ui-integration-test-report.md)保留测试与数据恢复记录。

[Linux cgroup v2 进程回收研究](testing/2026-12-19-cgroup-tree-lab/RESEARCH.md)和[复跑说明](testing/2026-12-19-cgroup-tree-lab/README.md)记录独立实验及其限制。测试记录只适用于对应版本和环境。

[容器 C0 证据记录](testing/2026-12-29-container-c0/03-evidence.md)包含源码审计、验证摘要、原生截图和复现实验。后续开发进度见主线计划。

[容器工作台分阶段验收记录](testing/2026-12-29-container-workbench/01-acceptance.md)记录 C1 至 C7 的验收范围、结果和回退边界。

[版本变更记录](../CHANGELOG.md)记录已交付版本的用户可见变化。
