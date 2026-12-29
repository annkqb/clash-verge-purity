# Clash Verge Purity

面向 **Clash Verge Rev**（macOS / Windows）的极简跨平台桌面工具（基于 **Tauri v2**，无 Electron、约 5 MB `.dmg`、平时 0 常驻）：一键自动配置外部控制器、隔离端口防风控检测节点 IP 纯净度，并全自动同步结果到 Clash Verge Rev 代理列表。

> 本项目灵感与检测思路基于 [tombcato/clash-ip-checker](https://github.com/tombcato/clash-ip-checker) 与 [yycy134679/clash-ip-checker](https://github.com/yycy134679/clash-ip-checker)，遵循 **GPL-3.0** 协议开源。完整设计文档见 [docs/DESIGN.md](docs/DESIGN.md)。

## 核心特性

- **开箱即用，双端免部署**：GitHub Actions 自动构建 macOS（`.dmg`）与 Windows（简体中文 `.exe` / `.msi`），无需安装 Python 环境。
- **全自动接入 Clash Verge Rev**：自动识别配置目录与当前激活订阅，一键行级开启外部控制器，测完自动写入订阅专属 Extend Script 并热重载内核，免手动导入。
- **隔离测速防账号风控**：默认通过 Mihomo 独立测速端口隔离流量，不切全局、不影响本机正常上网；同时可选开启「测速时禁止敏感应用联网」（内置 18 组公开规则，本地缓存内联加载，默认关）。
- **紧凑节点展示规范**：
  - 仅 IPPure 极速（默认，单球）：`原节点名 |✓或中文落地|🔵4|🟢住宅原生`
  - IPPure + Ping0 双源（双球）：`原节点名 |✓或中文落地|🔵4 🔵10|🟢住宅原生`
  - 球色：`⚪✕` 失败 · `🔵` 0–15% · `🟢` 16–30% · `🟡` 31–50% · `🟠` 51–70% · `🔴` 71–100%
  - Clash 场景标签：`🟢住宅原生` / `🟡注册养号` / `🟠只流媒体` / `🔴机房广播` / `⚪超时`
- **平时 0 常驻 + 定时自动唤醒**：写入系统原生定时任务（macOS `launchd` / Windows Task Scheduler XML，支持休眠唤醒补跑与电池模式），支持每天 / 每三天 / 每一周，到点静默检测完发系统通知（如 `03:50 Clash 已检测 IP 纯净度` + 5 格简报）后进程彻底退出。

## 安装与常见问题

### macOS
1. 下载对应架构的 `.dmg`（Apple Silicon 选 `aarch64`，Intel 选 `x64`），将 **Clash Verge Purity.app** 拖入「应用程序（Applications）」文件夹（**注意**：不要在 `.dmg` 内直接开启定时任务）。
2. 由于开源版本未使用付费 Apple 开发者证书签名，首次打开若提示「已损坏」或「无法验证开发者」，在终端执行一行命令解除隔离属性即可：
   ```bash
   xattr -cr "/Applications/Clash Verge Purity.app"
   ```

### Windows
1. 下载 `.exe`（NSIS 中文安装程序）或 `.msi` 安装运行即可。
2. 首次运行若弹出 Windows SmartScreen 提示，点击「更多信息 → 仍要运行」。

## 本地开发构建

前置依赖：Node.js 22+、Rust stable 工具链。

```bash
npm install
npm run build
cd src-tauri && cargo test
# 打包本机安装包
cd .. && npm run tauri -- build
```

## 开源协议

[GPL-3.0](LICENSE)
