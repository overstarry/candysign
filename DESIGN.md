---
name: CandySign
description: Precision GaN power telemetry & control center (Rust + GPUI)
components:
  menu-panel:
    width: "420px"
  console-window:
    width: "980px"
    height: "740px"
    minWidth: "660px"
    minHeight: "470px"
  floating-widget:
    width: "320px"
    height: "312px"
---

# Design System: CandySign Desktop (GPUI)

## Creative Direction: "Precision GaN Instrument"

CandySign 面向制糖工厂小电拼（CoCan Mirror / CP-02S）桌面电源工作台，采用工业级精密仪器视觉语言：**暖陶瓷浅色（CandySign Ceramic）**与**黑曜石深色（CandySign Obsidian）**双主题，统一沉淀于 `desktop/src/design.rs` 并注入 `gpui-kit` 全局 `Theme`。

核心原则：
- **表面层级清晰**：暖调画布承载圆角卡片（`12px`）与凹陷仪表槽（`9px`），告别纯白表单堆叠。
- **五通道电气色系一致**：`A`（钴蓝）、`C1`（信号橙）、`C2`（翡翠绿）、`C3`（紫罗兰）、`C4`（玫红）贯穿多段功率总线进度条、端口徽标、实时微曲线与历史多通道折线图。
- **数字严格等宽**：所有功率、电压、电流、电量、百分比与时间戳均启用 `tnum` OpenType 特性，实时刷新零抖动。
- **状态文字优先规则**：所有在线、过期、离线、热态与写操作确认均由清晰文案与语义徽章共同表达，不单靠颜色传递含义。
- **安全与诚实可视化**：采样断层严格分段绝不平滑伪造连线；离线/过期读数锁定写入并醒目标注；场景和规则执行前始终保留带固定操作脚的安全复核页。

## Color Tokens (`desktop/src/design.rs`)

| Token | Ceramic Light | Obsidian Dark | Role |
|---|---|---|---|
| `canvas` | `#F5F3EE` | `#111110` | Window & workspace backdrop |
| `surface` | `#FFFFFF` | `#1A1917` | Elevated cards & header |
| `well` | `#F1EEE8` | `#141312` | Recessed metric tiles & chart wells |
| `sidebar` | `#ECE9E2` | `#151413` | Grouped navigation rail |
| `ink` | `#191715` | `#F4F1EC` | Primary typography & active readouts |
| `ink_muted` | `#7C766E` | `#7A746C` | Captions, idle ports, secondary hints |
| `brand` | `#E05206` | `#F97316` | CandySign Signal Orange CTA & active indicators |
| `ok` / `warn` / `danger` | `#059669` / `#B45309` / `#DC2626` | `#34D399` / `#FBBF24` / `#F87171` | Connection, thermal & safety tones |

## Signature Components

- **Brand Mark (`brand_mark`)**：暖橙渐变圆角底座与象牙白闪电，呼应 `Resources/AppIcon-v1.png`。
- **Multi-Segment Power Bus Bar (`power_bus_bar`)**：自定义 GPUI `canvas` 绘制，按 160 W 总预算以 25%/50%/75% 刻度展示各活跃端口的真实占比，并在临时配额编辑中实时反映草案分配与超限告警。
- **Precision Area Telemetry Chart (`telemetry_chart` / `sparkline`)**：带水平参考网格、柔和面积填充与末端实时圆点，严格按 `segment` 分段不跨缺口连线。
- **Grouped Control Center Shell (`desktop/src/console.rs`)**：`216px` 四分组左对齐导航栏（监控 / 设备 / 编排 / 系统）+ 底部实时设备心跳卡。
- **CoCan Mirror OLED Preview (`desktop/src/console/controls.rs`)**：状态屏页顶部的黑曜石玻璃屏预览，同步反映当前亮度、屏显优先模式、待机动画与整点报时状态。
