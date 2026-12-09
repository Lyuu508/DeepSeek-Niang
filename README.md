# DeepSeek娘 · DeepSeek-Niang

一款面向 Windows 与 Android 的本地优先 AI 陪伴软件，让不同人格拥有各自延续的聊天、记忆与虚拟日常。

**[下载 v0.1.6 Windows EXE](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.6/DeepSeek-Niang_0.1.6_windows-x64-setup.exe) · [下载 v0.1.6 Android APK](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.6/DeepSeek-Niang_0.1.6_android-arm64.apk) · [安装与首次使用](#安装与首次使用)**

**v0.1.6 正式版**将心情、来源和五项关系进度放在 Windows 聊天右栏下方，并优化双端入口、媒体问答、豆包语音和二维码配对。[发布页](https://github.com/Lyuu508/DeepSeek-Niang/releases/tag/v0.1.6) · [功能与配置](docs/V016_OPTIMIZATION.md) · [更新日志](CHANGELOG.md)

Windows 安装包来自 `3f25fcb`，Android 更新修复包来自 `8a1f12b`。如果 v0.1.5 提示 APK 已下载但安装时无法访问 GitHub，请用浏览器下载上方 APK 后直接覆盖安装。[Windows 原版验收报告](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.6/TEST-REPORT.md) · [Android 覆盖 v0.1.5](https://github.com/Lyuu508/DeepSeek-Niang/actions/runs/47292070564) · [Android 覆盖原 v0.1.6](https://github.com/Lyuu508/DeepSeek-Niang/actions/runs/47292097805) · [SHA-256 校验](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.6/SHA256SUMS.txt)

v0.0.10 为 Windows 和 Android 更新海洋主题，包含三视图生成的角色素材、主题配色、深海夜色和全套页面设计。[设计与验收](docs/V010_OCEAN_UI.md) · [素材清单](assets/branding/ocean-art.json)

v0.0.6 的桌宠已整合到 Windows 主客户端。透明角色能在桌面上自动走动，也支持直接拖动、点击挥手和双击聊天。[使用与验收](docs/phases/05-desktop-pet.md) · [dsh-pet 动画署名](apps/companion/src/desktop-pet/media/NOTICE.md)

看图和视频抽帧可在聊天中使用。授权后使用 DeepSeek Flash 分析画面。可连接本机或局域网 ComfyUI 生图，并在「设置 → 语音」用豆包语音朗读。[功能与配置](docs/V016_OPTIMIZATION.md)

两端可从聊天中使用本机朗读和语音输入。「设置 → 语音」包含本机音色、录音转写和原创元音唱段试听。[系统语音的设备要求](docs/phases/07-voice-singing.md)

## 现实时间与虚拟生活

v0.1.5 的「关系与日常」新增虚拟生物钟、精力和按人格时区分组的生活时间轴。可选择作息偏好，允许后台陪伴或启用 DeepSeek 生活决策。Windows 和 Android 均随应用启动本机核心。[使用与升级](docs/V015_RUNTIME.md)

## 让聊天慢慢积累

每个人格都有独立的聊天时间线，不必为了继续聊天反复新建会话。你可以调整名字、性格与称呼，管理重要记忆，查看关系、情绪和虚拟生活记录。

- **独立人格**：聊天、记忆、关系和日常按人格区分。
- **本地保存**：历史记录保存在设备上，不依赖云数据库或 NAS。
- **电脑与手机衔接**：通过局域网扫码配对，同步允许共享的记录。
- **可控的主动交流**：自行选择频率、安静时段，以及是否允许模型生成分享。

聊天使用你自己的 DeepSeek API Key，需要联网并承担相应 API 费用。本地优先不代表离线模型；聊天及允许引用的相关资料会发送至 DeepSeek。

进入「设置 → 记忆 → 她的日记本」可查看人格的独立日记，核对原始聊天、工具活动或虚拟生活来源。自动写日记、主动引用和配对同步可按需开启。v0.1.5 的日记入口在「本地数据」。[自主回忆与日记本说明](docs/V013_AGENT_DIARY.md)

[数据库备份与离线恢复](docs/V014_AUDIT.md#数据库备份与恢复)

## 界面预览

v0.1.5 的界面截图含已安装 Windows 客户端、Android 模拟器和单独标记的浏览器夹具。[生活界面截图](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.5/UI-EVIDENCE.zip)

v0.1.3 的日记截图来自已安装的 Windows 客户端和 Android 模拟器。[日记本截图和浏览器验证图](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.3/UI-EVIDENCE.zip)

v0.1.2 的安装后截图和共同回忆交互截图见本次报告。截图资料标注了 Windows 托管运行器、Android 模拟器或浏览器夹具来源。[界面截图 ZIP](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.2/UI-EVIDENCE.zip)

v0.1.1 返工的桌面与竖屏修改前后截图、布局测量及浏览页已打包，使用合成数据的浏览器窗口验证。[v0.1.1 界面对照 ZIP](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.1-acceptance.1/UI-COMPARISON.zip) · [v0.0.10 海洋主题预览](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.0.10/UI-EVIDENCE.zip)

## 主要功能

| 体验 | 当前提供的功能 |
| --- | --- |
| 持续聊天 | 每个人格一个永久聊天空间；流式回复、停止生成、重新生成及历史回复查看 |
| 自定义人格 | 创建和切换人格，调整名字、性格、称呼与聊天偏好 |
| 长期记忆 | 从明确表达中整理偏好、计划和约定。可检索、纠正、收藏和查看来源，也可控制哪些记忆能被引用 |
| 共同回忆 | 从当前人格聊天收录真实记录，沿时间轴浏览、收藏和跳转来源 |
| 找回旧话题 | 按当前话题检索相关旧聊片段，与长期记忆共用有限上下文预算 |
| 关系与情绪 | 查看熟悉、信任、好感、亲密、舒适及变化历史；关系和情绪状态参与回复上下文 |
| 局域网同步 | 电脑出码、手机扫码；同步聊天、人格、记忆及相关陪伴记录，保留离线后的补传机制 |
| 虚拟生活 | 本机核心根据真实时间推进虚拟作息和活动，查看精力、日记、兴趣及来源记录 |
| 主动分享与用量 | 本机执行节点可从已授权的事件、共同回忆和日常结果挑选话题，按预算调用 DeepSeek。配对设备同步已发送记录 |

自动记忆和旧聊检索采用本地规则，可能遗漏或未命中。重要信息建议手动核对、保存，不承诺无限记忆。

## 下载安装

### v0.1.6 正式版

| 平台 | 安装包 | 适用范围 |
| --- | --- | --- |
| Windows | [下载安装程序 EXE](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.6/DeepSeek-Niang_0.1.6_windows-x64-setup.exe) | Windows 10/11，x64 |
| Android | [下载 ARM64 APK](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.6/DeepSeek-Niang_0.1.6_android-arm64.apk) | Android 10 及以上，ARM64 |

可直接覆盖安装 v0.1.5。Android 继续使用原包名 `io.local.deepseekcompanion` 和签名证书，版本代码为 1017。[SHA-256 校验](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.6/SHA256SUMS.txt) · [构建记录](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.6/BUILD-RESULTS.json)

### v0.1.5 正式版

| 平台 | 安装包 | 适用范围 |
| --- | --- | --- |
| Windows | [下载安装程序 EXE](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.5/DeepSeek-Niang_0.1.5_windows-x64-setup.exe) | Windows 10/11，x64 |
| Android | [下载 ARM64 APK](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.5/DeepSeek-Niang_0.1.5_android-arm64.apk) | Android 10 及以上，ARM64 |

从 v0.1.4 直接覆盖升级。Windows 安装器沿用 `NotSigned` 分发方式，可在核对摘要后按系统提示手动安装。Android 包名为 `io.local.deepseekcompanion`，版本代码为 1016。局域网同步新增作息记录需要两端升级到同一版本。[SHA-256 校验](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.5/SHA256SUMS.txt) · [开发与验收](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.5/TEST-REPORT.md)

### v0.1.4 正式版

| 平台 | 安装包 | 适用范围 |
| --- | --- | --- |
| Windows | [下载安装程序 EXE](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.4/DeepSeek-Niang_0.1.4_windows-x64-setup.exe) | Windows 10/11，x64 |
| Android | [下载 ARM64 APK](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.4/DeepSeek-Niang_0.1.4_android-arm64.apk) | Android 10 及以上，ARM64 |

可直接覆盖安装 v0.1.3。Windows 包的 Authenticode 状态为 `NotSigned`，应用内启动安装器仍要求 Windows 信任的签名。Android 正式身份为 `io.local.deepseekcompanion`，版本代码为 1015。[SHA-256 校验](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.4/SHA256SUMS.txt) · [原生测试报告](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.4/TEST-REPORT.md)

### v0.1.3 正式版

| 平台 | 安装包 | 适用范围 |
| --- | --- | --- |
| Windows | [下载安装程序 EXE](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.3/DeepSeek-Niang_0.1.3_windows-x64-setup.exe) | Windows 10/11，x64 |
| Android | [下载 ARM64 APK](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.3/DeepSeek-Niang_0.1.3_android-arm64.apk) | Android 10 及以上，ARM64 |

两端均已验证从 v0.1.2 正式版覆盖升级。Android 正式身份为 `io.local.deepseekcompanion`，版本代码为 1014。[SHA-256 校验](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.3/SHA256SUMS.txt) · [验收报告](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.3/TEST-REPORT.md)

### v0.1.2 正式版

| 平台 | 安装包 | 系统要求 |
| --- | --- | --- |
| Windows | [下载安装程序 EXE](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.2/DeepSeek-Niang_0.1.2_windows-x64-setup.exe) | Windows 10/11，x64 |
| Android | [下载 ARM64 APK](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.2/DeepSeek-Niang_0.1.2_android-arm64.apk) | Android 10 及以上，ARM64 |

Android 原正式身份是 `io.local.deepseekcompanion`。v0.1.1 的 `.acceptance` 使用独立安装身份，本次未取得匹配的验收签名，请保留现有验收版及其数据。[SHA-256 校验](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.2/SHA256SUMS.txt) · [测试报告](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.2/TEST-REPORT.md)

### v0.1.1 双端界面返工验收包

| 平台 | 安装包 | 系统要求 |
| --- | --- | --- |
| Windows | [下载安装程序 EXE](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.1-acceptance.1/DeepSeek-Niang_0.1.1_windows-x64-setup.exe) | Windows 10/11，x64 |
| Android | [下载 ARM64 APK](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.1-acceptance.1/DeepSeek-Niang_0.1.1_android-arm64-acceptance.apk) | Android 10 及以上，ARM64 |

两个安装文件均来自源码提交 `6b762c9`，可从现有发布页下载并核对 SHA-256。[发布页](https://github.com/Lyuu508/DeepSeek-Niang/releases/tag/v0.1.1-acceptance.1) · [SHA-256 校验清单](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.1-acceptance.1/SHA256SUMS.txt) · [构建报告](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.1-acceptance.1/BUILD-RESULTS.json) · [测试报告](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.1-acceptance.1/TEST-REPORT.md)

Android 继续沿用已公开 v0.1.1 验收包的包名 `io.local.deepseekcompanion.acceptance`、证书和版本代码 1012，已在模拟器核对覆盖安装。原正式应用和早期测试应用各自拥有独立的数据空间。已装验收版的用户可以从发布页手动下载本次同版本修订。[APK 验签记录](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.1-acceptance.1/ANDROID-ACCEPTANCE-VERIFICATION.json) · [Android 安装说明](docs/INSTALL_ANDROID.md)

### v0.0.10 测试版

| 平台 | 安装包 | 系统要求 |
| --- | --- | --- |
| Windows | [下载中文主客户端 EXE（内含桌宠）](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.0.10/DeepSeek-Niang_0.0.10_windows-x64-setup.exe) | Windows 10/11，x64 |
| Android | [下载 ARM64 APK](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.0.10/DeepSeek-Niang_0.0.10_android-arm64-isolated-test.apk) | Android 10 及以上，ARM64 |

[版本说明](https://github.com/Lyuu508/DeepSeek-Niang/releases/tag/v0.0.10) · [SHA-256 校验清单](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.0.10/SHA256SUMS.txt) · [签名信息](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.0.10/SIGNING-IDENTITIES.json)

普通用户选择 EXE 或 APK 即可，无需下载源码归档、构建日志或开发工具。

**升级前先保全数据，不要先卸载、清除应用数据或删除数据库。** v0.0.10 的 Android 安装身份为 `io.local.deepseekcompanion.test2`，应用名称为“DeepSeek娘 扫码测试版”。该版本满足从 v0.0.9 test2 更新的签名与版本条件，实际手机覆盖升级仍待验收；不能覆盖 v0.0.1 原身份或早期 `.test` 应用，也不能自动读取它们的私有数据。

## 安装与首次使用

1. **下载并校验。** 从上面的官方 Release 下载对应安装包，对照 SHA-256 清单。已有用户先阅读[升级与数据保护说明](docs/USAGE.md#升级与数据保护)。
2. **安装 Windows 版。** 完全退出旧程序后运行 EXE。启动后打开顶栏「桌宠」，勾选「显示桌宠」。缺少 WebView2 时，使用微软官方运行库。v0.1.6 正式 EXE 沿用未做 Authenticode 签名的分发方式，系统可能提示未知发布者。请保留系统防护。
3. **安装 Android 版。** 按系统提示为所用浏览器或文件管理器临时允许安装 APK。若提示签名冲突，停止并保留旧应用及数据，不要通过卸载来强行安装。
4. **配置聊天。** 打开“设置”，先验证安全存储，再保存自己的 DeepSeek API Key。密钥由本机系统安全存储保管，不要贴到 Issue、聊天记录或公开截图中。
5. **开始使用。** 进入默认人格聊天，或通过「人格管理」创建自己的角色。在「设置 → 记忆」核对和管理长期记忆，v0.1.5 请打开「本地数据」。
6. **连接另一台设备。** 两端使用同一版本，接入可互访的同一局域网。在「设置 → 同步」用电脑显示连接码、手机扫一扫。v0.1.5 请打开「局域网同步」。有线电脑和同一路由器下的 Wi-Fi 手机也可配对。
7. **按需开启日常与分享。** 在陪伴设置中调整虚拟日常、主动交流、安静时段和通知。新建配置的主动消息与模型生成默认关闭；升级保留原设置。模型生成需要另外开启并设置预算。

在电脑端勾选分享 API 配置后，软件才会通过加密连接交接本机配置。v0.1.6 支持分享 DeepSeek 和豆包语音配置。遇到配置冲突时保留手机的值。解除配对后，如需撤销已复制的密钥，请在手机删除密钥或到对应提供商轮换。

更多步骤见[使用说明](docs/USAGE.md)与[常见问题](docs/FAQ.md)。

## v0.1.1 更新重点

- 聊天移除「发送范围」并重排工具栏。设置分类、人格卡、陪伴面板与手机窄屏布局均已调整。
- 聊天支持多图拖放、粘贴、预览与授权识别，亦可直接发起视频问答。表情库可导入 dsh-meme 清单与本地图片。
- 配对可从电脑安全交接三类 API 配置。应用更新显示下载进度，并在安装前保存 SQLite 快照。

[查看完整更新日志](CHANGELOG.md)

## 测试版限制与注意事项

- **实机体验仍待验收。** 自动化、原生构建及部分安装检查，不等于真实手机、家庭网络和真实 DeepSeek 已全部验证。
- **虚拟生活按设备归属推进。** 配对后由电脑负责日常计划，独立运行的手机可在系统允许的范围内执行。
- **后台送达不保证。** 没有云推送；Android 被停止或系统限制时，同步和通知可能延迟。
- **记忆与费用有边界。** 自动整理可能遗漏；相关资料加入聊天仍会消耗输入 Token。未知用量或费用不会当作免费。
- **同步不能替代备份。** 数据库和备份目前未做数据库级加密，删除也不代表历史事件或独立备份中的原文已彻底擦除。
- **两端请使用同一版本。** 旧版混用可能因数据版本不同而拒绝同步；不提供一键无损降级，也未完成 Android 跨安装身份的完整迁移工具。

当前验证范围和待核实问题见[验证说明](docs/VALIDATION.md)。

## 后续计划

主分支中的内置 DeepSeek娘 使用沉浸房间和可展开的心情与关系状态。她会在书桌旁阅读、到床上躺卧，并在回复时回到房间中央。自建人格沿用聊天气泡界面。[场景设计与验证](docs/LIVING_SCENES.md) · [测试版安装说明](docs/SCENE_PREVIEW.md)

后续方向包括 B站授权媒体接入、非语音音频分析、带歌词的自然歌声，以及可选的 NAS 常驻节点。

[查看开发计划](DEVELOPMENT_PLAN.md)

## 文档与反馈

- [使用说明](docs/USAGE.md) · [常见问题](docs/FAQ.md)
- [更新日志](CHANGELOG.md) · [历史版本](https://github.com/Lyuu508/DeepSeek-Niang/releases)
- [问题反馈](https://github.com/Lyuu508/DeepSeek-Niang/issues) · [安全说明](SECURITY.md)
- [贡献指南](CONTRIBUTING.md) · [提交问题或建议](https://github.com/Lyuu508/DeepSeek-Niang/issues/new/choose)
- [开发与构建](docs/BUILDING.md) · [文档与验证索引](docs/README.md)

反馈时请提供两端版本、系统版本、复现步骤和脱敏错误信息，不要上传 API Key、配对二维码、私钥或私人数据库。

**许可证状态：** 当前仓库尚未提供项目级许可证，源码与素材的使用及再分发许可仍需明确。
