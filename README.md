# Clash Verge Purity

面向 **Clash Verge Rev**（macOS / Windows）的极简跨平台桌面工具（基于 **Tauri v2**，无 Electron、约 10 MB、平时 0 常驻）：一键自动配置外部控制器、隔离端口防风控检测节点 IP 纯净度，并全自动同步结果到 Clash Verge Rev 代理列表。

> 本项目灵感与检测思路基于 [tombcato/clash-ip-checker](https://github.com/tombcato/clash-ip-checker) 与 [yycy134679/clash-ip-checker](https://github.com/yycy134679/clash-ip-checker)，遵循 **GPL-3.0** 协议开源。完整设计文档见 [docs/DESIGN.md](docs/DESIGN.md)。

## 核心特性

- **开箱即用，双端免部署**：GitHub Actions 自动构建 macOS（`.dmg`）与 Windows（`.exe` / `.msi`），无需手动安装 Python 环境。
- **全自动接入 Clash Verge Rev**：自动识别配置目录与当前激活订阅，一键自动开启外部控制器，测完自动写入订阅专属 Extend Script 并热重载内核，免手动导入。
- **隔离测速防账号风控**：默认通过 Mihomo 独立测速端口隔离流量，不切全局、不影响本机正常上网；同时可选开启「测速时禁止敏感应用联网」（内置 18 组公开规则，默认关）。
- **紧凑节点展示规范**：
  - 仅 IPPure 极速（默认，单球）：`原节点名 |✓或中文落地|🔵4|🟢住宅原生`
  - IPPure + Ping0 双源（双球）：`原节点名 |✓或中文落地|🔵4 🔵10|🟢住宅原生`
  - 球色：`⚪✕` 失败 · `🔵` 0–15% · `🟢` 16–30% · `🟡` 31–50% · `🟠` 51–70% · `🔴` 71–100%
  - Clash 场景标签：`🟢住宅原生` / `🟡注册养号` / `🟠只流媒体` / `🔴机房广播` / `⚪超时`
- **平时 0 常驻 + 定时自动唤醒**：写入系统原生定时任务（macOS `launchd` / Windows 任务计划），支持每天 / 每三天 / 每一周，到点静默检测完发系统通知（如 `03:50 Clash 已检测 IP 纯净度` + 简报摘要）后进程彻底退出。

## 开源协议

[GPL-3.0](LICENSE)
