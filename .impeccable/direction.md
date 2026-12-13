# Direction

CandySign 桌面端（Rust + GPUI 0.3 + GPUI Kit）采用 **Precision GaN Instrument（精密氮化镓工业仪表）** 视觉方向。

- 模式：Operate；面向制糖工厂小电拼（CoCan Mirror / CP-02S）的常驻菜单栏浮层、控制中心与桌面悬浮 HUD。
- 视觉：CandySign Ceramic 暖陶瓷浅色 + CandySign Obsidian 黑曜石深色双主题，CandySign 信号橙（`#E05206` / `#F97316`）作为核心交互强调色，五端口固定通道色串联多段总线负载条、徽标与面积走势图。
- 结构：菜单栏浮层 `420px` 宽（总功率总线卡 + 五端口可展开遥测卡）；控制中心 `980×740`（`216px` 四分组左对齐侧边栏 + 底部实时硬件心跳卡 + 卡片式功能工作区）。
- 原则：等宽数字（`tnum`）、状态文字优先、断采严格分段、凭据仅存系统钥匙串、所有写操作与自动化授权均经安全复核页。
