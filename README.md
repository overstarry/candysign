# CandySign

小电拼充电器桌面客户端。菜单栏或托盘显示整机或指定端口的功率，控制中心提供供电、记录、诊断、状态屏、事件与连接设置。主程序使用 Rust、[GPUI](https://github.com/zed-industries/gpui) 和 [GPUI Kit](https://github.com/longbridge/gpui-kit)。

## 开始使用

在仓库根目录运行。Rust 版本由 [rust-toolchain.toml](rust-toolchain.toml) 固定，首次构建需访问 GitHub 和 Cargo 软件源。平台依赖与构建检查见 [开发说明](desktop/README.md)。

```sh
cargo run --locked --manifest-path desktop/Cargo.toml
```

1. 打开面板的「控制中心 → 连接与偏好」，粘贴设备专属 HTTPS MCP 地址，点击「验证并保存」。该地址相当于访问凭据，请勿贴入截图、命令行或问题单。
2. 应用先读取设备资料与状态，成功后将地址保存到系统凭据库。下次启动自动读取。应用不会自动导入 Codex 配置。
3. 在「端口总览」查看读数。打开「供电控制」或「状态屏」可预览操作及其影响。手动操作需要确认，自动执行需要在规则页单独授权。

| 阶段 | 能力 |
| --- | --- |
| P0 监控 | 8 个只读工具、端口与总功率、连接和充电状态、自动刷新、断线提示、休眠恢复 |
| P1 控制 | 10 个写工具、批量开关、5 种策略、2 种温控、功率配额草案、亮度与待机设置 |
| P2 历史 | 本地 SQLite、会话与电量、定时录制、前后对比、设备样本、CSV / JSON 导出 |
| P3 诊断 | PD、线材、快充协议、信号与温度、事件记录、可选系统通知和夜间免打扰 |
| P4 场景与多设备 | 五套场景预设、自定义组合、四种规则触发条件、逐步执行记录、设备切换与端口别名 |
| P5 扩展 | 局域网 JSON 和 Prometheus、MQTT v5 只读遥测、系统快捷指令命令、桌面悬浮组件 |

功率配额 0 W 会关闭对应端口。关口会中断供电，调整策略或配额可能触发重新协商。MCP 没有提供当前全局策略、端口开关和临时配额的直接查询，界面会区分「已受理」「已读回确认」和「结果未知」。写请求不会自动重发。

## 场景和规则

1. 从菜单栏进入「场景」，预览日常办公、夜间静音、笔电优先、小家电或桌面简洁。也可以在「供电控制」和「状态屏」的确认页点击「加入场景草稿」，调整顺序后命名保存。
2. 在「自动化规则」选择本地时间、设备接入、持续低功率或协议变化。默认只记录事件、提醒或建议场景，需要系统弹窗时在「事件与通知」启用通知。
3. 如需无人值守执行，在指定规则上点击「授权自动执行」，核对全部步骤及影响，再确认单次会话授权。每次只授权一条规则。控制中心顶部可以撤销，已下发的操作仍可能生效。
4. 每个场景按序执行。中途停止后，在「事件与通知」查看逐步结果，在「场景」重新预览尚未下发的步骤。不会自动回滚或重试结果未知的写入。

「连接与偏好」可继续添加设备、切换设备和设置端口别名。仅当前设备采样和触发规则，切换、断线、休眠、修改设备档案或退出会撤销自动执行授权。

## 扩展与组件

在「扩展与组件」输入设备的私网 IPv4 读取本地指标，或订阅已有的 MQTT 遥测流。两种来源都只用于独立查看，未混入 MCP 历史或自动化。支持的数据格式、验证条件与限制见 [扩展说明](desktop/README.md#扩展与组件)。

## 运行选项

- `-- --demo` 仅使用演示面板和模拟读数，不访问设备、系统凭据库或历史库。
- `-- --window` 在 macOS 使用普通窗口。Windows 和 Linux 默认使用普通窗口。
- `-- --no-tray` 禁用托盘，关闭最后一个窗口后退出。
- `-- --widget` 启动桌面悬浮组件。程序已打开时，在「扩展与组件」中点击「打开悬浮组件」可复用当前采样。
- `-- --power` 返回最近 75 秒内采样的总功率，`-- --status-json` 返回带时间戳和时效标识的完整端口读数。两个命令均直接退出，可用于系统快捷指令。

macOS 使用 `⌘R` 刷新、`⌘,` 打开控制中心、`⌘Q` 退出。Windows/Linux 使用对应的 Ctrl 组合键。

## macOS 本地打包

安装包含 SDK 的 Xcode 后执行 `bash scripts/build-macos.sh`，生成 `dist/CandySign Desktop.app`。已有同名应用时会另加时间戳。脚本使用本地临时签名，未做公证或发布。图标源文件和提示词保留在 [Resources](Resources/)。

## Windows 本地打包

安装 MSVC Rust 工具链和 Visual Studio C++ Build Tools 后执行 `powershell scripts/build-windows.ps1`，生成 `dist/CandySign-<版本>-x64.msi`、便携 ZIP 及 SHA-256 文件。MSI 构建还需要 `cargo install cargo-wix --locked` 和 WiX Toolset v3.11；只需便携包时传入 `-SkipMsi`。

Windows 发布签名、CI Secret、SmartScreen 信任与发布资产检查见 [发布手册](RELEASE.md)。

MSI 为当前用户安装到 `%LOCALAPPDATA%\Programs\CandySign Desktop`，无需管理员权限，并创建开始菜单及卸载入口、添加用户 PATH。直接运行新版 MSI 会卸载旧版程序文件后升级；卸载只删除安装文件、快捷方式和 PATH 项，保留应用数据、历史库、设备档案及系统凭据。

发布脚本会使用 SHA-256 摘要和时间戳签名二进制与 MSI。本机证书可用 `powershell scripts/build-windows.ps1 -CertificatePath <pfx> -CertificatePassword <密码>`；部署到证书存储时可用 `-CertificateSubject "CandySign"`。CI 在 `WINDOWS_PFX_BASE64` 和 `WINDOWS_PFX_PASSWORD` 就绪时签名，否则必须显式传入 `-SkipSigning` 才能发布。签名记录写入 `dist/windows-signing-manifest.json`，发布前可用 `signtool verify /pa /all <文件>` 确认证书与时间戳有效。

未签名或声誉积累不足的安装包，Windows SmartScreen 可能提示发布者未知。应使用公开可信 CA 的代码签名证书并始终带 RFC 3161 时间戳；签署每个正式二进制和 MSI，不重复签署已签文件。证书私钥只保存于 CI Secret、硬件令牌或托管签名服务，不提交或放入产物。EV/OV 证书可立即或更快获得 SmartScreen 信任；OV 通常仍需安装量和下载后声誉积累。首次发布可暂存未签名版本供测试，但不能当作正式下载入口。

当前本地验证平台为 Apple Silicon macOS。Windows/Linux 的构建和实机行为仍需验证。[DESIGN.md](DESIGN.md) 与 [VALIDATION.md](VALIDATION.md) 保留的是旧 Swift 版记录。
