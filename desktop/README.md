# CandySign Desktop

运行方式和首次连接见 [项目首页](../README.md)。桌面端使用 [独立 GPUI 仓库](https://github.com/zed-industries/gpui) 发布的 `gpui 0.3.0`。为了使用已迁移的组件和平台层，Cargo 固定到 [GPUI Kit e4017e99](https://github.com/longbridge/gpui-kit/blob/e4017e99e9bf629be9122f70dd29906b9c702b71/Cargo.toml)。保留 `Cargo.lock`，更新 Kit 时同时检查原生平台的依赖树和窗口测试。

## 构建与检查

从 `desktop/` 执行。需要 rustup、Git 和系统开发工具。首次运行将使用仓库指定的 Rust 1.100.1，不修改其他项目的默认工具链。

```sh
rustup toolchain install --no-self-update
cargo tree --locked -i gpui
cargo fmt --check
cargo clippy --locked --all-targets --features ui-tests -- -D warnings
cargo test --locked --features ui-tests
cargo build --locked
cargo run --locked -- --help
```

- macOS 需要 Xcode 和 SDK。执行 `bash ../scripts/build-macos.sh` 打包本机架构的应用，检查 Info.plist、签名和命令行入口。
- Windows 使用 MSVC Rust 工具链和 Visual Studio C++ Build Tools。执行 `powershell ../scripts/build-windows.ps1` 生成 x64 MSI、便携 ZIP、SHA-256 校验文件和签名清单；MSI 另需 `cargo-wix` 与 WiX Toolset v3.11，`-SkipMsi` 可跳过安装器。二进制嵌入图标、版本信息、每监视器 DPI 清单和 `asInvoker` 权限声明。MSI 使用固定 UpgradeCode 执行当前用户范围内的自动升级，卸载保留用户数据、历史库、设备档案和凭据。发布构建默认要求签名，测试时可显式传入 `-SkipSigning`；正式产物必须使用可信 CA 证书和时间戳，避免 SmartScreen 提示发布者未知。
- Linux 需要图形会话、GPU/Vulkan 驱动和 Secret Service。托盘使用 StatusNotifierItem，在没有托盘宿主的环境可加 `--no-tray`。Linux 默认关闭最后一个窗口即退出。Ubuntu 24.04 可安装以下构建依赖。

```sh
sudo apt-get update
sudo apt-get install -y gcc g++ clang pkg-config libfontconfig-dev libwayland-dev \
  libxkbcommon-x11-dev libx11-xcb-dev libssl-dev libzstd-dev libasound2-dev \
  libvulkan1 vulkan-validationlayers
```

## 数据流与约束

- `main.rs`、`tray.rs`、`ui.rs` 处理窗口、托盘、面板与隔离的演示模式。`console.rs` 和 `console/` 处理十个页面、输入校验和操作确认。
- `monitor.rs` 调度刷新并维护读数时效。窗口打开时目标间隔 10 秒，后台、离线或定时录制时 30 秒。请求串行处理，忙时跳过自动轮询。休眠时停采，唤醒后重新识别并刷新。75 秒以上的旧读数禁止用于控制。
- `service.rs` 在后台线程处理网络、凭据库与 SQLite。地址只写到系统凭据库，保存失败时保留原连接。macOS 使用钥匙串，Windows 使用凭据管理器，Linux 使用 Secret Service。快速采样更新端口和充电位图，约每分钟更新温控、屏幕和 PD，约每五分钟重读设备身份。手动刷新执行完整读取。
- `mcp.rs` 处理 HTTPS、JSON-RPC、SSE、会话及分页工具发现。关闭重定向和传输层自动重试。会话失效时只重放读调用。验证失败、设备切换、负载或可读配置变化、确认过期时取消写入。写入后重新读取，通讯异常保留结果未知状态。
- `device.rs` 定义从 1 开始的端口、位图、设备上限和操作参数。端口按设备返回的序号排序，0 W 代表关口，非零配额至少 18 W，校验单口上限及总预算。CP-02S 支持额外屏显选项。
- `history.rs` 按设备序列号的 SHA-256 摘要划分数据。应用数据目录中的 `history.sqlite3` 存储偏好、端口规格、时序样本和事件，默认持续保留。数据文件及 `exports/` 下的导出均为本机明文，导出完成后界面提示完整路径。导出只包含所选时段和设备的采样字段，不包含地址和原始序列号。
- `diagnostics.rs` 根据设备实际报告的 PD、PPS、EPR、线材和电池字段生成提示。系统通知默认关闭，同一提示 30 分钟内只发送一次，可设置本地时间 23 点至次日 7 点免打扰。

## MCP 覆盖

| 功能 | 工具 |
| --- | --- |
| 识别设备 | `get_machine_facts`、`get_device_info` |
| 采集端口 | `get_port_details`、`get_charging_status`、`get_port_pd_status`、`get_port_stats` |
| 读取配置 | `get_temperature_mode`、`get_display_config` |
| 充电策略与温控 | `set_charging_strategy`、`set_usba_charging_mode`、`set_temperature_mode` |
| 供电控制 | `turn_on_port`、`turn_off_port`、`set_port_power_allocation` |
| 屏幕与报时 | `set_display_intensity`、`set_status_display_mode`、`set_idle_display`、`set_hourly_chime` |

## 读数口径

- 输出功率由 mV × mA ÷ 1,000,000 得到。连接、充电、端口通断分开处理。持续低功率提示要求先观察到充电，且连续 5 分钟低于 1 W，不据此推断电池已满。
- 设备内存样本缺少时间戳，只按序号画图。本机采样用 Unix 秒记时，界面展示本地时间。电量按连续同负载样本做梯形积分，离线、休眠、重启、换设备、换负载和超时均断开。区间采用左闭右开，只计入完整落在区间内的采样间隔。费用按输出侧 Wh 估算，未计电源转换损耗。
- 可选择近 1 小时、24 小时、7 天、30 天并回看前一段，图表按时间桶显示均值，峰值基于原始样本。会话列表最多显示 40 段，事件最多显示 80 条。
- 定时录制提供 10、30、60 分钟。最近一次录制的区间快捷入口和最近一次操作对比保留在本次运行中，原始采样持续写入本地库。操作对比使用写前复核样本及至少 3 分钟后的首个有效读数。两次读数的差异也可能受负载影响。

## 验证边界

默认测试使用回环模拟服务、临时 SQLite 和 GPUI 测试窗口。只读真机测试 `mcp::live_reads` 默认跳过，单独启用时通过标准输入接收私有地址。不得把地址写入测试夹具、参数、日志或截图。模拟写入只能验证请求、确认和错误处理，无法证明硬件实际执行。CI 配置覆盖三个操作系统，本地实测平台为 Apple Silicon macOS。

## 多设备、场景和权限

- `automation.rs` 定义预设、动作列表、设备档案及规则判定。每台设备独立设置名称、端口别名、场景和规则。自定义场景包含 1–16 步。保存规则时复制动作，移除源场景不会隐式修改已有规则。
- 设备档案按 PSN 摘要保存在应用数据目录的 `devices.json`。文件采用临时文件替换，保存时加锁并校验旧版本，防止另一进程覆盖较新配置。现有 SQLite 表结构不变，旧凭据可继续使用。新增连接写入以摘要区分的系统凭据条目。设备地址不进入档案，名称与别名请勿包含访问令牌。
- 仅监控当前设备，切换时先从凭据库取出目标地址，校验设备身份并取得读数后再切换。新连接失败则保留原连接。切换、断线、睡眠和修改档案会撤销自动执行权限。更改规则或重新启动后需要重新授权。
- 每日时间按系统本地时区和实际采样分钟匹配，错过不补执行。规则需要连续有效采样，持续低功率要求同一设备曾在该端口充电且连续 5 分钟低于 1 W。规则在本次监控期间各自冷却 30 分钟。应用关闭时不运行。
- 操作按顺序逐项校验。写前检查身份、负载、读数时效和授权，写后检查可读状态。无法直接查询的操作只记录受理情况。日志写入失败、结果未知、拒绝、读回异常或负载更换会停止后续步骤。恢复仅重新预览未发送的步骤，已发出但结果未知的步骤需要人工核对。

## 扩展与组件

接口定义参照厂商的 [MQTT、Telemetry 与本地指标参考](https://thecandysign.com/cocan/zh/mqtt/reference/)。`integrations.rs` 的只读任务与设备写入通道相互独立。可在没有 MCP 读数时单独查看。一次只运行一个附加数据源，停止、切换设备或休眠会断开。结果显示接收时间和源端口 ID，避免把零起始的指标编号当作 MCP 端口序号。

| 入口 | 行为及限制 |
| --- | --- |
| JSON | 输入私网 IPv4 和可选端口，每 3 秒抓取 `/metrics.json`。预期 `ports` 数组，按 mV、mA 读取 `voltage_mv/current_ma`、`vout_mv/iout_ma` 或 `voltage/current`。具体固件字段需实机确认。 |
| Prometheus | 同一输入方式抓取 `/metrics`。按 `id` 配对 `ionbridge_port_voltage` 和 `ionbridge_port_current`，缺项和非有限值会中止。HTTP 仅在可信局域网使用，禁用代理和重定向。 |
| MQTT v5 | 使用 `mqtts://主机:8883/PSN` 和可选用户密码。仅私网 IPv4 或回环地址允许匿名 `mqtt://`。订阅 `device/<psn>/telemetry/+` 的非保留消息，解析 Protobuf `TelemetryData` 中的历史样本和功率分配。只展示历史数组末条数据与配额，不把历史数据称为实时输出。 |
| 桌面组件 | `widget.rs` 创建 GPUI 悬浮窗口。展示当前设备总功率、各口功率、时间和连接状态。与控制中心共享采样，过期隐藏功率。 |
| 快捷指令 | 在 macOS 控制中心复制命令，粘贴到快捷指令的「运行 Shell 脚本」。`--power` 输出瓦数，过期返回非零退出码。`--status-json` 返回本地最后一组完整样本，包含 `unix_seconds`、`fresh`、`watts` 和 `ports`。只读 SQLite，不连接设备。 |

MQTT 需要已经有权限订阅的 Broker 和正在推送的遥测流。客户端不发送开启遥测、切换 Broker 或控制供电的命令。没有有效数据时会提示验证失败。局域网、MQTT、设备切换及权限隔离均有本地测试，真实 Broker、设备本地端点及多台实体设备仍需单独验证。
