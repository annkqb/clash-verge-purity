# Clash Verge Purity

面向 **Clash Verge Rev**（macOS / Windows）的跨平台桌面工具：零配置自动检测代理节点 IP 纯净度（IPPure + Ping0 双源），并全自动同步结果到 Clash Verge Rev 代理列表，支持隔离测速防风控、定时静默检测与通知栏简报。

> 本项目灵感与检测逻辑基于开源项目 [tombcato/clash-ip-checker](https://github.com/tombcato/clash-ip-checker) 及 [yycy134679/clash-ip-checker](https://github.com/yycy134679/clash-ip-checker)，遵循 **GPL-3.0** 协议开源。

## 核心规划

- **开箱即用**：通过 GitHub Actions 自动构建 macOS（`.dmg`）与 Windows（`.exe`）安装包，无需手动安装 Python 环境。
- **全自动接入 Clash Verge Rev**：自动识别配置目录与当前激活订阅，自动配置外部控制器（External Controller），测完自动写入订阅专属 Extend Script 并热重载内核，免手动导入。
- **隔离测速防账号风控**：通过 Mihomo 独立测速监听端口运行检测，不切换系统全局模式，不影响本机正常分流上网。
- **紧凑节点展示规范**：
  ```text
  原节点名 |✓或真实中文落地|🔵IPPure 🟢Ping0|🟢住宅原生
  ```
  - 落地一致显示 `|✓|`，不一致自动翻译并标注真实中文国家/地区名；
  - 球色分级：`⚪✕` 失败/超时 · `🔵` 0–15% · `🟢` 16–30% · `🟡` 31–50% · `🟠` 51–70% · `🔴` 71–100%；
  - 属性场景：`🟢住宅原生` / `🟡注册养号` / `🟠只流媒体` / `🔴机房广播` / `⚪超时`。
- **定时测速与通知栏简报**：支持托盘常驻、定时自动检测、完成时间系统通知及通知栏简报。

## 开源协议

[GPL-3.0](LICENSE)
