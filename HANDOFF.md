# Clash Verge Purity — Windows 端开发交接文档（给 Antigravity）

> 交接日期：2026-12-29  
> 项目仓库：`https://github.com/annkqb/clash-verge-purity`（分支：`main`）  
> 目标平台：**Windows（`.exe` / `.msi`）** & macOS（`.dmg`）  
> 技术栈：**Tauri v2（Rust + React/TypeScript + Vite）**，不使用 Electron，GPL-3.0 开源。

---

## 1. 当前项目进度（已完成项）

目前所有 4 个初版里程碑已经完成并在 macOS 上验证编译通过（`cargo test` 4/4 通过，成功打出 `5.23 MiB` macOS `.dmg`）：

- **设计定稿与规则**：
  - `docs/DESIGN.md`：已与用户确认的完整产品与架构规格（**请严格遵守，不要擅自新增复杂表格、YAML 粘贴框或多余 Tab**）。
  - `rules/sensitive-groups.json`：已从公开通用底座提取的 **18 组敏感服务规则**（不含任何私人订阅/证书）。
- **Rust 核心后端（`src-tauri/src/`）**：
  - `config.rs`：设置项（`AppSettings`）与上次简报（`LastReport`）持久化。
  - `verge.rs`：跨平台 Clash Verge Rev 目录探测（Windows `%APPDATA%\io.github.clash-verge-rev.clash-verge-rev`）、一键开启外部控制器、构建隔离测试 YAML、生成 Extend Script、热重载更新 `clash-verge.yaml`。
  - `mihomo.rs`：Mihomo REST API 客户端（`PUT /configs?force=true` payload 模式，兼容 Service Mode `SAFE_PATHS`；空闲本地端口分配）。
  - `checker/{country,format,ippure,ping0,mod}.rs`：IPPure / Ping0 检测、国旗与中文地区智能校验（一致 `✓` / 不一致显示中文国名 / 未知 `?`）、球色分级、批量隔离检测编排、清除标签。
  - `sensitive.rs`：加载 18 组敏感服务公开规则并转换为 Mihomo `REJECT` 规则。
  - `scheduler.rs`：macOS `launchd` 与 Windows `schtasks` 定时任务管理。
  - `notify.rs`：跨平台系统原生通知（macOS `osascript` / Windows PowerShell WinRT Toast）。
  - `main.rs` + `lib.rs`：区分 GUI 窗口与 `--scheduled` 无头静默模式（平时 **0 常驻**，到点系统拉起测完发通知后退出）。
- **极简单页前端（`src/App.tsx`, `src/styles.css`）**：
  - 固定单页清爽卡片风（`480 × 620`，跟随系统深浅色），无 YAML 框、无节点大表格、无多余 Tab。
  - 含：顶部 Clash Verge 状态栏（一键开启外部控制器 + 轻确认重启）、全量检测 & 清除标签、5 格客观属性简报、测速源下拉栏、定时检测开关（每天/每三天/每一周 + 可输入可下拉时间框）、测速时禁止敏感应用联网开关（默认关 + 18 组多选下拉栏）。
- **CI/CD（`.github/workflows/`）**：
  - `ci.yml`（macOS + Windows 双端构建与单元测试）
  - `release.yml`（打 `v*` Tag 自动编译上传 macOS `.dmg` 与 Windows `.exe` / `.msi`）

---

## 2. 已锁定的核心产品规则（切勿擅自更改）

1. **极简窗口定位**：结果直接回 Clash Verge Rev 代理页查看，本软件只做“自动检测、配置同步、定时调度与极简简报”。
2. **默认测速源**：`仅 IPPure 极速`（放下拉栏第一项且默认，单球显示）；第二项为 `IPPure + Ping0 双源`（双球显示）。
3. **节点命名格式**（紧凑无多余空格、末尾无竖线、无方括号）：
   - 仅 IPPure：`原节点名 |✓或中文落地|🔵4|🟢住宅原生`
   - 双源模式：`原节点名 |✓或中文落地|🔵4 🔵10|🟢住宅原生`
   - 球色：`⚪✕` 失败 · `🔵` 0–15 · `🟢` 16–30 · `🟡` 31–50 · `🟠` 51–70 · `🔴` 71–100
   - **Clash 代理页场景标签**：`🟢住宅原生` / `🟡注册养号` / `🟠只流媒体` / `🔴机房广播` / `⚪超时`
4. **简报与系统通知规则**：
   - 简报卡片只显示 **5 格客观属性**（**不要**假地区统计格）：`🟢住宅原生` · `🟡住宅广播` · `🟠机房原生` · `🔴机房广播` · `⚪超时`。
   - 系统通知标题：`HH:MM Clash 已检测 IP 纯净度`（例如 `03:50 Clash 已检测 IP 纯净度`），正文附 5 格简报一行汇总。
5. **操作按钮与定时设置**：
   - 只保留手动全量检测（「立即检测并同步到 Clash」+「清除标签」），**不要**「仅测家宽」按钮或范围选项。
   - 定时周期下拉栏固定 3 项：`每天` / `每三天` / `每一周`。
   - 定时时间控件必须支持**下拉选择 + 直接键盘输入 `HH:MM`**。
   - 「测速时禁止敏感应用联网」开关**默认关闭**，开启后通过**多选下拉栏**选择 `rules/sensitive-groups.json` 中的 18 组服务。

---

## 3. Windows 开发环境所需依赖（请先检查并安装）

在 Windows 10/11 上继续开发、调试和打包本项目（Tauri v2），需要以下依赖：

1. **Git for Windows**
   - 检查：`git --version`
   - 安装：`winget install --id Git.Git -e`
2. **Node.js (v20 或 v22 LTS，含 npm)**
   - 检查：`node --version && npm --version`
   - 安装：`winget install --id OpenJS.NodeJS.LTS -e`
3. **Visual Studio Build Tools 2022（C++ 桌面开发工具链，Rust MSVC 编译必需）**
   - 必须包含工作负载：**Desktop development with C++**（MSVC v143 生成工具 + Windows 10/11 SDK）
   - 安装：`winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`
4. **Rust 工具链（`rustup`，`x86_64-pc-windows-msvc`）**
   - 检查：`rustc --version && cargo --version`
   - 安装：`winget install --id Rustlang.Rustup -e`（安装后重启终端执行 `rustup default stable-x86_64-pc-windows-msvc`）
5. **Microsoft Edge WebView2 Runtime**
   - Windows 11 默认内置；Windows 10 如未安装：`winget install --id Microsoft.EdgeWebView2Runtime -e`

依赖就绪后，在项目根目录执行：
```powershell
npm install
npm run build
cd src-tauri
cargo test
```
开发联调：`npm run tauri dev`  
构建 Windows 安装包（`.exe` / `.msi`）：`npm run tauri build`（首次打包会自动下载 NSIS/WiX 缓存，建议保持代理通畅）。

---

## 4. 下一步待完成的 6 项核心完善与真机调试任务

在正式发布 `v0.1.0` 前，请按顺序完成以下 6 项修复与实测（详见前期代码审计结论）：

1. **测速中途关窗保护 & 单实例防撞锁（高优先级）**
   - 在 `src-tauri/src/lib.rs` 拦截 `WindowEvent::CloseRequested`：当 `is_running == true` 时阻止直接杀进程，先触发 `cancel_flag` 并等待还原 Clash 配置后再关闭窗口，防止残留隔离端口或临时 `REJECT` 规则。
   - 增加基于文件的单实例运行锁（如 `app_data_dir()/running.lock`），防止定时任务 `--scheduled` 与手动检测并发冲突。
2. **18 组敏感服务 `REJECT` 规则本地缓存 + 内存展开（高优先级）**
   - 当前 `src-tauri/src/verge.rs` 将 18 个远程规则集写成 Mihomo `rule-providers`（`path: ./ruleset/...`），在 Clash Verge Service Mode 下可能触发 `SAFE_PATHS` 限制，或因直连 GitHub 超时卡住热重载。
   - 改为：由本软件通过本机 Clash 代理提前拉取并缓存规则文本至 `app_data_dir()/ruleset_cache/`，测速重载时直接解析展开为纯内存内联 `rules`（`DOMAIN` / `DOMAIN-SUFFIX` / `DOMAIN-KEYWORD` / `IP-CIDR` 等），彻底消除 `SAFE_PATHS` 报错与重载超时。
3. **`verge.yaml` 精准行级修改（中优先级）**
   - 当前 `enable_external_controller()`（`src-tauri/src/verge.rs`）用 `serde_yaml` 整文件反序列化再写回，可能改变用户的缩进、注释或 `test_list` 多行字符串。
   - 改为精准行级正则替换，只修改或追加 `enable_external_controller: true` 与 `external-controller: 127.0.0.1:9097`，不改动其余内容。
4. **Windows 真机实测（隔离端口 + IPPure/Ping0 + 外部控制器重启 + Toast 通知）**
   - 在朋友的 Windows Clash Verge Rev 上实际验证：
     - `listeners` 独立测速端口热重载是否正常工作、不切全局；
     - `reqwest` 访问 IPPure（`my.123169.xyz/v1/info` / `my.ippure.com/v1/info`）与 Ping0（`ping0.cc`）的真实成功率（必要时优化 Ping0 请求头或回退逻辑）；
     - `restart_clash_verge()` 在 Windows 上的实际安装路径探测（补充注册表 / 进程路径探测，不局限于固定两个路径）；
     - Windows PowerShell Toast 通知在 `--scheduled` 无头模式下能否正常弹出且不闪黑框（建议用 `CREATE_NO_WINDOW` flag `0x08000000`）。
5. **定时任务跨平台边界完善 + Windows 中文安装包**
   - **Windows**：将 `src-tauri/src/scheduler.rs` 的简单 `schtasks /SC` 升级为标准 Task Scheduler XML 导入（开启 `<StartWhenAvailable>true</StartWhenAvailable>` 休眠唤醒补跑、`<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>` 笔记本电池模式也运行）。
   - **macOS**：`scheduler.rs` 检测 `current_exe()` 若位于 `/Volumes/`，友好报错提醒用户先将 App 拖入 `/Applications` 再开启定时任务。
   - **Windows 安装包本地化**：在 `src-tauri/tauri.conf.json` 增加 `bundle.windows.nsis.languages = ["SimpChinese", "English"]`。
6. **轻量排障脚栏 & README 完善**
   - 窗口最底部加一行极淡小脚栏：`v0.1.0` + `打开日志目录`（不破坏极简感）。
   - 调试通过后更新 `README.md`（补充界面截图、macOS 未签名 `xattr -cr` 说明、Windows 安装说明），然后打 `v0.1.0` Tag 触发 GitHub Actions 发布双端安装包。
