# v0.1.4 安全与系统稳定性审计

源码审计基线为 GitHub `main` 的 `1b15e5610440470d154caad38db2d78e2655e22a`。v0.1.3 正式安装包来自 `e42f82ea246a0e74c107d20d564c3a2565960945`。Android 官方工具核对了该版实际 APK 的 `io.local.deepseekcompanion`、ARM64、版本代码 1014 与原证书，候选版本代码递增至 1015。[v0.1.3 发布证据](https://github.com/Lyuu508/DeepSeek-Niang/releases/tag/v0.1.3)

## Gemini 的六项判断

| 优先级与结论 | 核对结果 | 文件与验证 |
| --- | --- | --- |
| P2 · 已确认部分覆盖缺口并修复 | 根工作区实际包含七个 crate。Cargo 通过路径依赖纳入同步、更新与视频。Tauri 和两个原生插件有各自入口，Windows 原生 crate 此前只编译并做安装冒烟。 | `scripts/check_workspaces.py` 直接读取四份 Cargo metadata。根 CI 增加格式、编译和依赖检查，Windows 包含实际 Tauri 测试。Android 打包编译两个原生插件，并在已签名 APK 的模拟器验收运行。 |
| P1 · 已确认认证弱点并修复 | v0.1.3 允许匿名完成握手，但三个受保护入口另查证书和授权。源码核对未发现匿名数据读取或写入证据。旧设置使新增路由依赖各自遵守上层认证。 | `crates/companion-sync/src/transport.rs`、`lib.rs` 和 `credentials.rs` 把扫码与同步隔离。真实 TLS 回归覆盖不带证书、其他设备证书、服务端证书不匹配、撤销、二维码过期与重复使用。 |
| P2 · 已确认兼容性问题并修复 | 旧地址筛选只放行 RFC 1918 IPv4。IPv6 本地地址在筛选和格式化两处失败。固定 `deepseek.local` 是证书名称，实际目的地仍按扫码或发现得到的地址连接。 | `transport.rs`、`discovery.rs`、Android NSD 和前端校验支持双栈。回环 TLS 通过 IPv4 和 IPv6。家庭网中 IPv6 ULA 与链路本地地址有待真实设备验收。 |
| P1 · Android 失败源于验收脚本 · 更新平台为合理范围 | 失败日志显示 APK 签名匹配且覆盖安装成功，最终断言发生在 WebView 未暴露的日记状态。后续用原截图识别证实文字存在。Windows x64 与 Android ARM64 是当前两套正式产物。 | `tests/android_upgrade.py` 保留界面和截图判断并新增 SQLite 保留验证。更新界面显示支持范围。[失败日志](https://github.com/Lyuu508/DeepSeek-Niang/actions/runs/46383959894/job/141729548482) · [原截图复核](https://github.com/Lyuu508/DeepSeek-Niang/actions/runs/46385469756) |
| P2 · 中文名称保留 · Unicode 路径由原生验收核实 | v0.1.3 的正式程序名仍为 DeepSeek娘，NSIS 已显示简体中文安装向导。仅根据名称无法确认乱码或升级故障。 | `.github/scripts/windows-upgrade.ps1` 在包含中文和空格的安装路径做真实覆盖安装及启动。Windows 实体机中文用户账户与不同组策略仍需设备验收。 |
| P2 · 合理设置 · 确认可修补依赖 | 精确锁定和独立 Tauri lockfile 有助于重现构建。RustSec 确认锁定的 `url 2.5.8` 与 `cookie 0.18.2` 含已公布缺陷。 | 锁文件升级至 `url 2.5.9` 与 `cookie 0.18.3`。没有大批升级。三份 Rust 锁文件与 npm 均进入依赖审计。[RustSec URL](https://rustsec.org/advisories/RUSTSEC-2026-0592) · [RustSec Cookie](https://rustsec.org/advisories/RUSTSEC-2026-0594) |

## 新发现与修复

| 优先级 | 问题、触发条件与实际影响 | 修复与检验 |
| --- | --- | --- |
| P1 | `companion-sync/src/lib.rs` 先导入远端事件，再判断同步游标是否越界。由已认证设备发来的无效同步请求可能在返回失败之前写入。 | 导入前检查身份、协议版本和游标。使用签名测试数据核对越界请求不会推进接收端游标。 |
| P1 | `companion-core/src/replication.rs` 复用相同设备 UUID 重新扫码时，旧代码可改写身份材料并保留旧事件游标。手机绑定主机失败时，也可能先保留新的信任行。 | UUID 固定对应证书和签名键。原身份显式重新配对仍可恢复。新增绑定与信任的同事务回滚、历史保留和设备重复检查。现有认证测试核对旧设备可继续同步。 |
| P1 | `companion-sync/src/credentials.rs` 依赖短期窗口与已配对身份。旧界面出码即赠予配置权限，完成后的凭据响应也可在窗口内再次领取。 | 增加默认关闭的独立授权，每项交接至多领取一次。二维码不含凭据。匿名、错证书、错令牌、撤销和超时的回归均通过回环测试。 |
| P1 | `companion-update/src/lib.rs` 的 GitHub 摘要缺失时仍继续检查校验清单。安装前只看已下载版本，无法识别同一版本被替换。 | 只有固定 GitHub HTTPS 接口给出两份有效摘要才进入下载。安装前核对当前发布、精确包名及摘要，随后验证系统签名或包身份。添加缺失摘要、版本、来源及替换文件测试。 |
| P1 | `publish-release.py` 正式发布硬编码要求升级自 v0.0.1。覆盖上一真实正式版的验收会被错误拒绝。 | 从版本账本解析上一个正式签名身份。发布核对双端原生覆盖结果、源码 SHA 和实际安装包摘要。 |
| P2 | `storage.rs` 的更新备份和迁移备份各自实现。部分失败路径会留下半成品。初次改动的全量回归还发现快照会继承 WAL 模式并留下附属文件。 | 两条路径使用统一的在线备份，临时文件改为独立数据库格式，验证 schema 和完整性，刷盘后发布。重跑 v1、v2、v3、v4、v6、v11 的保全与回滚测试。 |
| P2 | `companion-chat/src/proactive.rs` 将主动分享真实调用耗时截断为一分钟，令长等待的使用记录时间与实际不符。日常面板接收极端日期值会触发整数溢出。 | 保留完整单调时钟耗时并检查日期计算。现有过期、取消、预算和重启用例继续验证。新增极端日期输入用例。 |
| P2 | 主 WebView 发生 React 渲染异常时没有应用级恢复入口。 | 加入错误边界与重新载入操作。诊断从应用已保存数据重新读取。 |
| P3 | Android Keystore 与语音插件已有编译和安装覆盖。独立凭据恢复、硬件录音与系统语音测试覆盖仍有限。 | 明确平台入口和覆盖边界。Windows 使用原生 Credential Manager 验证，Android APK 使用现有系统签名和识别。完整语音硬件验收仍需要设备。 |

本轮没有把不提供客户端证书能完成旧握手、平台暂未支持、历史界面断言或未解依赖维护警告判为已发生的数据泄露。两个目前可发布平台的原生升级验收结果见对应 Actions 附件。

## TLS 与网络

同一个局域网端口在 TLS ClientHello 中区分临时配对与数据服务。扫码需当前邀请窗口、256 位随机令牌、Ed25519 和证书私钥证明，失败限次，邀请最长 120 秒。配对成功即消费二维码。手机与电脑互认后，正式同步要求 TLS 1.3、有效客户端证书、匹配的设备 UUID 和签名事件。撤销授权后，认证过但尚待处理的请求会重新检查。设备上已有的数据和提供商密钥继续由该设备管理。

现有已配对设备仍使用原证书及数据库身份。首次扫码使用新版的邀请路径。候选地址仅限私有或链路本地 IPv4、IPv6 ULA 与 IPv6 链路本地范围。链路本地 IPv6 使用接收设备自己的接口选择。公网地址、CGNAT 虚拟网段与生产回环地址维持关闭。家庭双端 Wi-Fi／网线、部分 IPv6 路由的发现和实机相机为独立验收项。NAS、虚拟组网的运行和授权策略保留为后续架构事项。

## 数据库备份与恢复

v0.1.4 延续 schema 12。既有迁移文件保留原校验值。旧库升级前先执行 SQLite Online Backup，再在事务内升级并检查表行数、外键和完整性。「本地数据 → 创建本机数据库备份」和应用内安装前的快照使用相同机制。备份失败时保留当前数据库及此前的完整快照。SQLite 与文件写入错误会中止操作，空间不足时不会把半成品当成完整副本。

桌面可用 `python scripts/restore_snapshot.py <备份文件> recovered-copy.sqlite3` 验证并恢复到新文件。工具检查迁移摘要与外键，拒绝覆盖现有文件。该副本用于离线恢复和检查。直接把旧副本覆盖到参与同步的设备会使检查点回退，需要另行处理配对、同步历史和私有媒体。API 凭据继续由系统安全存储管理。快照的聊天、日记及本地业务数据需要按用户的本机备份策略保存。当前工具保留先前的完整快照，是否清理由用户决定。物理断电与磁盘填满的验收尚未执行。

## 其他关键范围

- **陪伴、记忆和日记。** 现有证据过滤、全文索引、人格范围和墓碑进入回归。Windows 继续承担共享虚拟任务和主动生成。Android 在授权的前台条件承担未配对的日记写作。现有调度没有跨主机自动接管。模型调用保留前台抢占、免打扰、预算、幂等记录及 5–20 秒后台延迟。时间测试覆盖跨午夜和时钟倒退。专门的动态睡眠和精力子系统尚未在基线实现。
- **视频、语音和插件。** 媒体范围、选定人格、模型来源、第三方凭据存储与声明式插件权限进入审计。检查了 WebView CSP 和原生命令显式白名单。浏览器测试使用合成数据，视频及模型回环测量使用实际本地媒体注入或提供商协议夹具。真实第三方 API 费用和硬件语音尚未测量。
- **APK 和 EXE。** Android 应用升级由签名、包身份和版本共同约束。公开 v0.1.3 EXE 的 Authenticode 状态为 `NotSigned`。Windows 应用内启动更新需要 Windows 可验证的签名；正式 EXE 覆盖安装单独验证。第三方软件签名证书、全局发布身份和操作系统信任策略未变。
- **构建与供应链。** 根工作区包含七个原生库、服务与平台无关工具。Tauri 和 Keystore 锁文件独立审计，语音插件在 Android 打包时随主锁编译。普通 CI 仅有读取权限。对主分支执行同源原生构建，分开的验证任务检查真实产物。发布权限集中在通过验证后的正式任务。第三方关键 Actions 使用提交 SHA。
- **依赖与历史。** 此轮使用 Cargo Audit 0.23.0 核对 RustSec 数据库，并检查 npm 生产与开发依赖。修补后没有漏洞级扫描报项。RustSec 仍报告 Tauri 相关的 `chrono`、`proc-macro-error`、`zbus_names`、`zvariant`、`zvariant_derive` 停止维护及 `glib` Linux 构建路径警告。精确锁和版本保留用于与上游更新逐步核对。对主分支历史搜索了常见私钥标识、PAT 格式和签名文件名，输出仅保留位置。此项覆盖有限，并非完整秘密取证或许可证审批。

## 构建环境

CI 使用 Rust 1.99.0、Node.js 24 和 npm 锁文件，Android 使用 JDK 21、SDK 36、Build Tools 36.0.0 与 NDK 28.2.13676358。Windows 使用 GitHub 托管的 MSVC 工具和 WebView2。Tauri CLI、React、TypeScript 与 Rust 原生依赖版本以仓库锁文件为准。

本地可运行 `python3 scripts/check_workspaces.py`、`cargo test --workspace --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`python3 scripts/check_schema.py` 和 `npm run build`。原生 Windows 测试由 `scripts/build-windows.ps1` 运行。Android 覆盖安装验证使用原版与候选版的真实 APK，并限制夹具写入到专门的测试模拟器。


## v0.1.4 发布验收

双端正式安装包来自 `22b36a179ba0a3b65441f31a444f1bdb359b555a`。公开发布后已回下载 15 项附件并核对 SHA-256，原 v0.1.3 版本继续可用。[正式发布](https://github.com/Lyuu508/DeepSeek-Niang/releases/tag/v0.1.4) · [改动文件清单](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.4/CHANGED-FILES.txt) · [构建报告](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.4/BUILD-RESULTS.json)

- Android API 35 和 API 36 模拟器均验证了同签名覆盖安装、首装时间及 SQLite 人格、聊天、记忆和日记保留。API 36 另验证了共同回忆和日记界面。验收夹具在模拟器上使用 ADB 的调试权限，并等待 adbd 重连。安装包的原身份和签名校验仍由系统完成。[API 36](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.4/ANDROID-UPGRADE.json) · [API 35](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.4/ANDROID-UPGRADE-API35.json)
- Windows 在含中文和空格的路径覆盖升级。默认卸载保留 SQLite 档案，重装能读取同一档案。静默测试未找到匹配的快捷方式，互动安装和中文 Windows 用户账户仍需实机核对。[覆盖升级](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.4/WINDOWS-UPGRADE.json) · [卸载重装](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.4/WINDOWS-REINSTALL.json)
- 190 个 Rust 测试、27 个 Python 测试、5 项同步前端校验、浏览器主套件及平台回归通过。独立 SQLite 页数限制模拟触发 `SQLITE_FULL`，未提交写入回滚，原有测试记录与完整性保留。[自动化测试记录](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.4/AUTOMATED-TEST-RESULTS.txt) · [依赖清单与扫描](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.4/DEPENDENCIES.zip)
- 构建时 GitHub 正式 Android 签名变量不可用。对已通过编译的 ARM64 APK 使用本任务中已验证的原证书对应密钥离线签署。签名前后核对 APK 非签名内容，签名变量和历史 Release 保留原状。[签名与原生验收](https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v0.1.4/TEST-REPORT.md)

- 发布后用此提交的更新器访问实际 GitHub 正式版。Windows x64 和 Android ARM64 都发现了 v0.1.4，下载摘要和再次校验均匹配。同版本不会重复显示更新。[发布后的更新器验证](https://github.com/Lyuu508/DeepSeek-Niang/actions/runs/46560932128)

实体 Windows、实体 Android、家庭局域网与真实付费 API 的验证尚未完成。NAS 常驻和自动主机切换保留为后续事项。
