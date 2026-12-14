# Clash Verge Purity — 产品与技术架构设计文档

> 版本：v1.0 设计定稿  
> 适用平台：macOS（Apple Silicon / Intel `.dmg`）、Windows（x64 `.exe` / `.msi`）  
> 技术栈：Tauri v2（Rust 核心引擎 + React/TypeScript 轻量单页前端，不使用 Electron）  
> 开源协议：GPL-3.0（基于 `tombcato/clash-ip-checker` 与 `yycy134679/clash-ip-checker` 衍生）

---

## 1. 产品定位与设计原则

**Clash Verge Purity** 是专为 **Clash Verge Rev** 用户打造的极简 IP 纯净度自动管家：

- **结果回 Clash Verge Rev 看**：不在本软件里重复造复杂 YAML 编辑器或百行节点大表，所有检测结果直接自动同步进 Clash Verge Rev 代理列表。
- **平时 0 常驻**：打开即用、关闭即彻底退出；定时任务由系统原生调度器（macOS `launchd` / Windows Task Scheduler）静默无头拉起（`--scheduled`），跑完发系统通知后立刻退出进程。
- **零切全局、防账号风控**：默认通过 Mihomo `listeners` 独立测速端口隔离检测流量，本机所有其他软件始终留在 `rule` 分流模式，IP 零跳动；同时提供可选的 18 组敏感服务临时禁网（`REJECT`）双保险。

---

## 2. 单页极简 UI 布局（`480 × 600`，跟随系统深浅色）

从上到下共 4 个紧凑模块，无多余 Tab：

1. **顶部状态栏**
   - 正常连通：`🟢 已连接 · <当前订阅名>（<N> 节点）`
   - 外部控制器未开启：显示醒目按钮 **「一键开启外部控制器」** → 自动备份并修改 `verge.yaml` 与 `config.yaml`，弹出轻确认提示「配置已写入，是否立即重启 Clash Verge 生效？（约断网 2 秒）」，用户点确认后自动重启并重连。
   - Clash Verge 未运行：提示未运行 + 「启动 Clash Verge」快捷按钮。
2. **核心操作区**（默认全量检测，无“仅测家宽”分支）
   - 主按钮：**「立即检测」** ｜ 副按钮：**「清除标签」**
   - 检测中切换为进度条：`42 / 171 · 正在测 🇭🇰 香港 14 家宽` + **「停止」** 按钮。
3. **上次检测简报卡片**（5 格客观属性统计，不含假地区计数）
   - 标题行：上次检测完成时间与耗时
   - 5 格汇总：**`🟢住宅原生`** · **`🟡住宅广播`** · **`🟠机房原生`** · **`🔴机房广播`** · **`⚪超时`**
4. **底部配置区**
   - **测速源下拉栏**：
     1. **`仅 IPPure 极速`（默认，第一项）**
     2. `IPPure + Ping0 双源`
   - **定时自动检测**：总开关（默认关）
     - 周期下拉栏：`每天` / `每三天` / `每一周`
     - 时间选择框：支持下拉快选常用时间，也支持直接键盘输入 `HH:MM`（如 `03:50`）
     - 默认全量检测，电脑休眠错过时间点时支持唤醒补跑；若触发时 Clash Verge 未运行则静默退出。
   - **测速时禁止敏感应用联网**：开关（**默认关**）
     - 开启后展示**多选下拉栏**，包含来自公开底座的 **18 组敏感服务**（可自由勾选/取消），测试期间对所选服务临时注入 `REJECT` 并切断已有连接，测完或中断立即还原。

---

## 3. 节点命名与展示规范

### 3.1 格式
- **仅 IPPure 极速（默认，单球）**：
  ```text
  原节点名 |✓或中文落地国名|🔵4|🟢住宅原生
  ```
- **IPPure + Ping0 双源（双球，前 IPPure 后 Ping0）**：
  ```text
  原节点名 |✓或中文落地国名|🔵4 🔵10|🟢住宅原生
  ```
- 紧凑无多余空格，末尾无竖线、无方括号。

### 3.2 落地校验
- 从节点名提取声称地区（优先匹配港澳台等特例文本 → 国旗 Emoji Regional Indicators → 中文国家/城市名）；
- 与 IPPure 返回的 `countryCode` 对比：
  - 一致 → `✓`
  - 不一致 → 翻译为易读的中文国家/地区短名（如 `美国`、`香港`、`新加坡`）
  - 未获取到（IPPure 失败）→ `?`

### 3.3 球色分级（IPPure 与 Ping0 共用，不带 `%`）
- `⚪✕`：失败 / 超时
- `🔵`：0–15%
- `🟢`：16–30%
- `🟡`：31–50%
- `🟠`：51–70%
- `🔴`：71–100%

### 3.4 场景标签（写入 Clash Verge 节点名） vs 简报属性名（显示在软件与通知中）

| IP 属性与来源 | Clash 代理页节点标签 | 简报卡片 & 通知栏统计名 |
| :--- | :--- | :--- |
| 住宅 + 原生 | `🟢住宅原生` | `🟢住宅原生` |
| 住宅 + 广播 | `🟡注册养号` | `🟡住宅广播` |
| 机房 + 原生 | `🟠只流媒体` | `🟠机房原生` |
| 机房 + 广播 | `🔴机房广播` | `🔴机房广播` |
| 检测均失败 | `⚪超时` | `⚪超时` |

---

## 4. 系统通知格式

检测完成后发送操作系统原生通知（macOS Notification Center / Windows Toast）：

- **标题**：`<HH:MM> Clash 已检测 IP 纯净度`（例如 `03:50 Clash 已检测 IP 纯净度`）
- **正文**：`<订阅名>(<总数>)｜🟢住宅原生 <n> · 🟡住宅广播 <n> · 🟠机房原生 <n> · 🔴机房广播 <n> · ⚪超时 <n>`

---

## 5. 核心技术架构（Rust Backend）

```text
src-tauri/src/
├── main.rs            # 入口：区分 GUI 窗口模式 与 --scheduled 无头静默模式
├── lib.rs             # Tauri v2 命令注册与事件派发
├── config.rs          # 本软件配置与上次简报持久化（JSON）
├── verge.rs           # 跨平台 Clash Verge Rev 发现、外部控制器开启、Extend Script 写入、热重载
├── mihomo.rs          # Mihomo REST API 客户端（listeners 隔离注入、策略组切换、连接清理、恢复）
├── checker/
│   ├── mod.rs         # 批量检测编排、取消控制、结果汇总
│   ├── ippure.rs      # IPPure API (my.123169.xyz/v1/info & my.ippure.com/v1/info)
│   ├── ping0.rs       # Ping0 检测与 Cloudflare 拦截识别
│   ├── country.rs     # 国旗/中文名地区解析与 ISO-3166 中文国家表
│   └── format.rs      # 紧凑标签格式化与旧标签幂等剥离正则
├── sensitive.rs       # 18 组敏感服务公开规则加载与临时 REJECT 规则生成
├── scheduler.rs       # 跨平台系统定时任务（macOS launchd plist / Windows schtasks）
└── notify.rs          # 跨平台系统通知（含无头模式原生通知）
```

### 5.1 隔离测速与故障安全恢复
1. 检测启动前先读取当前 `clash-verge.yaml` 快照及各策略组当前选中节点；
2. 在内存中构造临时测试配置（**不覆盖用户原订阅文件**）：
   - 保持 `mode: rule`；
   - 增加临时 `proxy-groups`：`__IP_CHECKER__`（`type: select`，含全部待测节点）；
   - 增加临时 `listeners`：`127.0.0.1:<动态空闲端口>`，`type: mixed`，`proxy: __IP_CHECKER__`；
   - 若用户开启了「测速时禁止敏感应用联网」，在临时配置的 `rule-providers` 与 `rules` 顶部追加所选服务分组的 `REJECT` 规则，并调用 `DELETE /connections` 清理现存连接；
3. 通过 `PUT /configs?force=true`（`payload` 模式，兼容 Service Mode 的 `SAFE_PATHS` 限制）加载临时测试配置；
4. 逐节点切换 `__IP_CHECKER__`，所有检测请求走 `http://127.0.0.1:<临时端口>`；
5. 无论正常完成、用户点击停止或发生异常，最终均执行恢复流程：
   - 若有新结果，将 `NODE_TAGS` 写入当前订阅专属 Extend Script（首次自动 `.bak` 备份）并原地更新 `clash-verge.yaml`；
   - 通过 `PUT /configs?force=true` 重新加载干净的 `clash-verge.yaml`（自动拆除临时监听端口、临时组及临时 `REJECT` 规则）；
   - 恢复各策略组之前选中的节点（按原始名映射到新节点名）和原有模式。

---

## 6. 开源合规与 CI/CD 自动构建

- **隐私安全**：仓库内不包含任何私人订阅链接、API 密钥、证书私钥或节点配置；`rules/sensitive-groups.json` 仅包含公开分流规则集 URL 与公开域名。
- **自动发版**：配置 `.github/workflows/release.yml`，推送 `v*` Tag 时通过 `tauri-apps/tauri-action` 自动构建并发布：
  - macOS Apple Silicon (`.dmg`) & Intel (`.dmg`)
  - Windows x64 (`.exe` NSIS 安装包 / `.msi`)
