# 贡献指南

欢迎通过问题反馈、文档、测试和代码改进 DeepSeek娘。[新建反馈](https://github.com/Lyuu508/DeepSeek-Niang/issues/new/choose)

## 反馈问题与建议

遇到异常时，选择「故障反馈」，填写应用版本、系统与设备、复现步骤、实际表现和预期。扫码或同步问题请提供电脑与手机两端的版本和网络连接方式，覆盖升级问题请提供升级前后的版本。截图和相关错误片段可以帮助定位。

提出新想法时，选择「功能建议」，说明使用场景和希望实现的效果。提交前可以搜索已有 Issue，在相同话题中补充自己的观察。[已有问题与建议](https://github.com/Lyuu508/DeepSeek-Niang/issues)

Issue、PR 和附件会公开显示。请遮住 API Key、登录凭据、配对二维码和私人聊天，只提供排查所需的脱敏片段。潜在安全漏洞按安全说明中的渠道反馈。[安全与隐私说明](SECURITY.md)

## 开始开发

修改前阅读项目开发约束、架构说明和开发计划，了解对应功能的当前状态及历史记录。[开发约束](AGENTS.md) · [架构说明](docs/ARCHITECTURE.md) · [开发计划](DEVELOPMENT_PLAN.md)

从自己的 Fork 创建改动分支，以仓库最新 `main` 为基线。一次 PR 聚焦一个问题，说明改动原因，方便维护者核对影响范围。涉及较大设计调整时，可以先通过 Issue 讨论。

当前 CI 使用 Node.js 24 和 Rust 1.99.0。完整环境要求、原生依赖及构建命令见开发文档，依赖安装沿用仓库提交的锁文件。[开发与构建](docs/BUILDING.md)

在仓库根目录安装前端依赖并启动预览。

```bash
npm ci --ignore-scripts
npm run dev --workspace @deepseek/companion -- --host 127.0.0.1
```

浏览器预览和原生开发窗口的使用方式见构建文档。Windows 原生开发需要 MSVC、Windows SDK 和 WebView2。Android 原生开发使用 JDK 21、Android SDK 和对应 NDK，具体版本及构建选项以现有工作流和构建脚本为准。[原生构建工作流](.github/workflows/native-packages.yml)

## 保持兼容性

- Windows 和 Android 默认内置本地智能体核心，NAS 作为可选运行方式。新增业务逻辑优先放入可独立验证的共享核心，沿用现有扫码同步及单一后台任务归属机制。
- 涉及数据库与同步时，保留人格 UUID、聊天、记忆、日记及现有数据。新增迁移需兼容旧库，结合现有事务、备份和删除同步机制进行验证。
- API 凭据沿用系统安全存储。测试使用独立的合成数据，提交内容仅包含可公开的源码、素材和脱敏资料。
- 人物素材和第三方资源沿用各自的来源与授权说明。仓库当前尚无项目级许可证，使用与再分发范围以现有说明和相应权利人的授权为准。[仓库说明](README.md) · [桌宠素材声明](apps/companion/src/desktop-pet/media/NOTICE.md)

## 验证改动

按修改范围执行相关检查，并在 PR 中记录命令、结果和仍需验证的平台。下面列出常用入口，完整检查以现有 CI 为准。[CI 工作流](.github/workflows/ci.yml)

| 修改范围 | 常用检查 |
| --- | --- |
| 文档与 Issue 表单 | 检查内容、链接和 YAML 格式，运行 `git diff --check` |
| 共享 Rust 核心 | `cargo fmt --all -- --check`、`cargo test --workspace --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings` |
| React 与 TypeScript | `npm run typecheck`、`npm run build`、相关浏览器回归 |
| 数据库迁移与数据策略 | `python3 scripts/check_schema.py`、`python3 -m unittest discover -s tests -p 'test_*.py'`、相关 Rust 迁移与同步测试 |
| Tauri、Android 桥接和插件 | `python3 scripts/check_workspaces.py` 核对独立模块入口，再按原生构建工作流执行对应平台检查 |

Node 同步测试和聊天 UI 测试会读取 Rust 测试产生的二维码夹具，请先运行 Rust 测试。UI 回归需要 Chromium，运行方式见构建文档。

```bash
node --test tests/sync-model.test.mjs
npm run test:ui
```

测试记录请注明自动化测试、浏览器夹具、模拟器、真实设备或真实 API 等运行条件。未运行的检查写明原因，相关回归失败时继续排查并记录结果。

## 提交修改

向本仓库 `main` 提交 PR，说明解决的问题、主要改动、测试结果和未验证项。界面调整可以附 Windows 与 Android 对应尺寸的脱敏截图，数据迁移调整请说明旧数据保留情况。

应用版本、正式签名、Tag 和 Release 由维护者按对应版本的发布流程管理。贡献 PR 保持在本次改动范围内，发布相关修改需说明升级兼容性和验证依据。
