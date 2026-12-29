import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type SourceMode = "ippure" | "ping0" | "both";
type SchedulePeriod = "daily" | "every_3_days" | "weekly";

interface AppSettings {
  source: SourceMode;
  schedule_enabled: boolean;
  schedule_period: SchedulePeriod;
  schedule_time: string;
  block_sensitive: boolean;
  blocked_groups: string[];
}

interface ProfileSummary {
  uid: string;
  name: string;
  updated: number;
  is_active: boolean;
  node_count: number;
  has_backup: boolean;
  last_checked_at: string | null;
  last_check_kind: string | null;
}

interface VergeStatus {
  installed: boolean;
  clash_running: boolean;
  controller_enabled: boolean;
  controller_connected: boolean;
  api_url: string;
  active_uid: string;
  profile_name: string;
  node_count: number;
  profiles: ProfileSummary[];
  message: string;
}

interface LastReport {
  finished_at: string;
  finished_hm: string;
  duration_secs: number;
  profile_name: string;
  total: number;
  residential_native: number;
  residential_broadcast: number;
  datacenter_native: number;
  datacenter_broadcast: number;
  timeout: number;
}

interface SensitiveGroup {
  id: string;
  name: string;
  category: string;
}

interface ProgressEvent {
  done: number;
  total: number;
  current_node: string;
  last_tag: string;
  stage: string;
}

interface UpdateInfo {
  current_version: string;
  latest_version: string | null;
  has_update: boolean;
  repo_url: string;
  target_url: string;
}

const STAT_META = [
  {
    key: "residential_native" as const,
    label: "🟢 住宅原生",
    tipTitle: "🟢 住宅原生（Clash 显示：🟢住宅原生）",
    tipDesc: "全能首选 · 真家宽且归属地一致，AI / 社媒 / 流媒体全稳",
  },
  {
    key: "residential_broadcast" as const,
    label: "🟡 住宅广播",
    tipTitle: "🟡 住宅广播（Clash 显示：🟡注册养号）",
    tipDesc: "AI / 社媒抗风控 · 民用宽带段更抗风控，部分流媒体可能地区漂移",
  },
  {
    key: "datacenter_native" as const,
    label: "🟠 机房原生",
    tipTitle: "🟠 机房原生（Clash 显示：🟠只流媒体）",
    tipDesc: "看剧解锁稳 · 归属地一致且速度稳，但机房段易被 AI/平台风控弹盾",
  },
  {
    key: "datacenter_broadcast" as const,
    label: "🔴 机房广播",
    tipTitle: "🔴 机房广播（Clash 显示：🔴机房广播）",
    tipDesc: "普通兜底 · 适合下载或普通浏览，不建议登录重要账号",
  },
  {
    key: "timeout" as const,
    label: "⚪ 超时",
    tipTitle: "⚪ 超时（超时不等于不能用）",
    tipDesc:
      "可能是接口超时，或该节点 IP 触发了 IPPure/Ping0 的 Cloudflare 验证盾（浏览器可手动过盾，纯接口会被拦截），不等于节点不能用",
  },
];

function formatRelativeUpdated(updatedSec: number): string {
  if (!updatedSec || updatedSec <= 0) return "未更新";
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - updatedSec);
  if (diff < 60) return "刚刚";
  if (diff < 3600) return `${Math.floor(diff / 60)} 分钟前`;
  if (diff < 86400) return `${Math.floor(diff / 3600)} 小时前`;
  if (diff < 30 * 86400) return `${Math.floor(diff / 86400)} 天前`;
  if (diff < 365 * 86400) return `${Math.floor(diff / (30 * 86400))} 个月前`;
  return `${Math.floor(diff / (365 * 86400))} 年前`;
}

function formatCheckedStamp(checkedAt: string): string {
  // checkedAt 格式: "YYYY-MM-DD HH:MM"
  const now = new Date();
  const today = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
  const [datePart, timePart] = checkedAt.split(" ");
  if (datePart === today && timePart) return timePart;
  if (datePart && timePart) return `${datePart.slice(5)} ${timePart}`;
  return checkedAt;
}

function formatDuration(secs: number): string {
  if (secs < 60) return `${secs} 秒`;
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return s > 0 ? `${m} 分 ${s} 秒` : `${m} 分钟`;
}

function formatTimeInput(raw: string, prev: string): string {
  const digits = raw.replace(/\D/g, "").slice(0, 4);
  if (digits.length === 0) return "";
  if (digits.length <= 2) {
    if (prev.length > raw.length) return digits;
    return digits;
  }
  return `${digits.slice(0, 2)}:${digits.slice(2)}`;
}

export default function App() {
  const [status, setStatus] = useState<VergeStatus | null>(null);
  const [selectedUid, setSelectedUid] = useState<string>("");
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [report, setReport] = useState<LastReport | null>(null);
  const [groups, setGroups] = useState<SensitiveGroup[]>([]);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);

  const [checking, setChecking] = useState(false);
  const [progress, setProgress] = useState<ProgressEvent | null>(null);
  const [toast, setToast] = useState<{ text: string; kind: "info" | "ok" | "err" } | null>(null);
  const [pendingRestart, setPendingRestart] = useState(false);

  // 简报 5 格卡片悬停提示
  const [hoveredStat, setHoveredStat] = useState<number | null>(null);

  // 纯直接输入 HH:mm（自动插入冒号）
  const [timeInput, setTimeInput] = useState("04:00");

  // 18 组敏感服务多选下拉栏状态
  const [groupsOpen, setGroupsOpen] = useState(false);
  const groupsBoxRef = useRef<HTMLDivElement>(null);

  const showToast = useCallback((text: string, kind: "info" | "ok" | "err" = "info") => {
    setToast({ text, kind });
  }, []);

  const refreshStatus = useCallback(async () => {
    try {
      const s = await invoke<VergeStatus>("get_status");
      setStatus(s);
      setSelectedUid((prev) => {
        if (prev && s.profiles.some((p) => p.uid === prev)) return prev;
        return s.active_uid || s.profiles[0]?.uid || "";
      });
      if (s.controller_connected) {
        setPendingRestart(false);
      }
    } catch (e) {
      showToast(String(e), "err");
    }
  }, [showToast]);

  useEffect(() => {
    (async () => {
      await refreshStatus();
      const [cfg, rep, grps, ver] = await Promise.all([
        invoke<AppSettings>("get_settings"),
        invoke<LastReport | null>("get_last_report"),
        invoke<SensitiveGroup[]>("get_sensitive_groups"),
        invoke<string>("get_app_version"),
      ]);
      setSettings(cfg);
      setTimeInput(cfg.schedule_time);
      setReport(rep);
      setGroups(grps);
      setUpdateInfo({
        current_version: ver,
        latest_version: null,
        has_update: false,
        repo_url: "https://github.com/annkqb/clash-verge-purity",
        target_url: "https://github.com/annkqb/clash-verge-purity",
      });
      // 启动异步检查 GitHub 最新版本
      invoke<UpdateInfo>("check_github_update")
        .then((u) => setUpdateInfo(u))
        .catch(() => {});
    })();

    const unlistenProgress = listen<ProgressEvent>("check-progress", (event) => {
      setProgress(event.payload);
    });
    const unlistenClosing = listen<boolean>("closing-restore", () => {
      showToast("正在停止检测并安全恢复 Clash 配置，完成后自动关闭...", "info");
    });

    return () => {
      unlistenProgress.then((fn) => fn());
      unlistenClosing.then((fn) => fn());
    };
  }, [refreshStatus, showToast]);

  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (groupsBoxRef.current && !groupsBoxRef.current.contains(e.target as Node)) {
        setGroupsOpen(false);
      }
    };
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, []);

  const selectedProfile = useMemo(
    () => status?.profiles.find((p) => p.uid === selectedUid) ?? null,
    [status, selectedUid],
  );

  const persistSettings = useCallback(
    async (next: AppSettings, silent = false) => {
      setSettings(next);
      try {
        const saved = await invoke<AppSettings>("update_settings", { settings: next });
        setSettings(saved);
        if (!silent) {
          showToast(
            saved.schedule_enabled
              ? `设置已保存，系统定时任务已同步（${saved.schedule_time}）`
              : "设置已保存",
            "ok",
          );
        }
      } catch (e) {
        showToast(String(e), "err");
      }
    },
    [showToast],
  );

  const handleEnableController = async () => {
    try {
      const msg = await invoke<string>("enable_controller");
      setPendingRestart(true);
      showToast(msg, "info");
      await refreshStatus();
    } catch (e) {
      showToast(String(e), "err");
    }
  };

  const handleRestartVerge = async () => {
    try {
      showToast("正在重启 Clash Verge Rev...", "info");
      await invoke("restart_verge");
      setPendingRestart(false);
      setTimeout(() => {
        void refreshStatus();
      }, 2600);
    } catch (e) {
      showToast(String(e), "err");
    }
  };

  const handleLaunchVerge = async () => {
    try {
      await invoke("launch_verge");
      showToast("已启动 Clash Verge Rev，稍候刷新状态", "info");
      setTimeout(() => {
        void refreshStatus();
      }, 2500);
    } catch (e) {
      showToast(String(e), "err");
    }
  };

  const handleStartCheck = async () => {
    if (checking) return;
    setChecking(true);
    setProgress({
      done: 0,
      total: selectedProfile?.node_count ?? status?.node_count ?? 0,
      current_node: "正在准备隔离测速通道...",
      last_tag: "",
      stage: "preparing",
    });
    setToast(null);
    try {
      const rep = await invoke<LastReport>("start_check", {
        profileUid: selectedUid || null,
      });
      setReport(rep);
      const syncHint = selectedProfile?.is_active
        ? `检测完成并已自动同步至 Clash Verge（${rep.profile_name}，共 ${rep.total} 节点）`
        : `「${rep.profile_name}」检测完成（共 ${rep.total} 节点），已在扩展脚本就绪，切过去即可查看`;
      showToast(syncHint, "ok");
    } catch (e) {
      showToast(String(e), "err");
    } finally {
      setChecking(false);
      setProgress(null);
      await refreshStatus();
    }
  };

  const handleStopCheck = async () => {
    try {
      await invoke("stop_check");
      showToast("正在停止并恢复 Clash 配置...", "info");
    } catch (e) {
      showToast(String(e), "err");
    }
  };

  const handleClearTags = async () => {
    if (checking) return;
    try {
      const msg = await invoke<string>("clear_tags", {
        profileUid: selectedUid || null,
      });
      showToast(msg, "ok");
      await refreshStatus();
    } catch (e) {
      showToast(String(e), "err");
    }
  };

  const handleRestoreTags = async () => {
    if (checking) return;
    try {
      const msg = await invoke<string>("restore_tags", {
        profileUid: selectedUid || null,
      });
      showToast(msg, "ok");
      await refreshStatus();
    } catch (e) {
      showToast(String(e), "err");
    }
  };

  // IPPure / Ping0 独立勾选框（可单选其一，也可全选；至少保留勾选 1 个）
  const toggleSource = (which: "ippure" | "ping0") => {
    if (!settings) return;
    const hasIp = settings.source === "ippure" || settings.source === "both";
    const hasP0 = settings.source === "ping0" || settings.source === "both";
    const nextIp = which === "ippure" ? !hasIp : hasIp;
    const nextP0 = which === "ping0" ? !hasP0 : hasP0;
    if (!nextIp && !nextP0) {
      showToast("至少需要保留勾选一个测速源", "info");
      return;
    }
    const nextMode: SourceMode = nextIp && nextP0 ? "both" : nextIp ? "ippure" : "ping0";
    void persistSettings({ ...settings, source: nextMode }, true);
  };

  const commitTime = async (val: string) => {
    if (!settings) return;
    const digits = val.replace(/\D/g, "");
    let formatted = val.trim();
    if (digits.length === 4) {
      formatted = `${digits.slice(0, 2)}:${digits.slice(2)}`;
    }
    if (!/^\d{1,2}:\d{2}$/.test(formatted)) {
      showToast("请输入 4 位时间，例如 0530（将自动转为 05:30）", "err");
      setTimeInput(settings.schedule_time);
      return;
    }
    const [h, m] = formatted.split(":").map(Number);
    if (h > 23 || m > 59) {
      showToast("时间需在 00:00 至 23:59 之间", "err");
      setTimeInput(settings.schedule_time);
      return;
    }
    const normalized = `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}`;
    setTimeInput(normalized);
    if (normalized !== settings.schedule_time) {
      await persistSettings({ ...settings, schedule_time: normalized });
    }
  };

  const handleTimeChange = (raw: string) => {
    const formatted = formatTimeInput(raw, timeInput);
    setTimeInput(formatted);
    if (/^\d{2}:\d{2}$/.test(formatted)) {
      const [h, m] = formatted.split(":").map(Number);
      if (h <= 23 && m <= 59) {
        void commitTime(formatted);
      }
    }
  };

  const handleTestNotification = async () => {
    try {
      const msg = await invoke<string>("test_notification");
      showToast(msg, "ok");
    } catch (e) {
      showToast(String(e), "err");
    }
  };

  const toggleGroup = async (id: string) => {
    if (!settings) return;
    const exists = settings.blocked_groups.includes(id);
    const nextList = exists
      ? settings.blocked_groups.filter((g) => g !== id)
      : [...settings.blocked_groups, id];
    await persistSettings({ ...settings, blocked_groups: nextList }, true);
  };

  const groupedSensitive = useMemo(() => {
    const map = new Map<string, SensitiveGroup[]>();
    for (const g of groups) {
      const arr = map.get(g.category) ?? [];
      arr.push(g);
      map.set(g.category, arr);
    }
    return Array.from(map.entries());
  }, [groups]);

  const pct =
    progress && progress.total > 0
      ? Math.min(100, Math.round((progress.done / progress.total) * 100))
      : 0;

  const ippureChecked = settings?.source === "ippure" || settings?.source === "both";
  const ping0Checked = settings?.source === "ping0" || settings?.source === "both";

  return (
    <main className="app-shell">
      {/* 1. 顶部 Clash Verge 状态栏 + 从新到旧订阅选择栏 */}
      <section className="card status-card">
        <div className="status-row">
          <div className="status-left">
            <span
              className={`dot ${
                status?.controller_connected
                  ? "dot-ok"
                  : status?.clash_running
                    ? "dot-warn"
                    : "dot-off"
              }`}
            />
            <span className="status-text">
              {status ? status.message : "正在检测 Clash Verge Rev..."}
            </span>
          </div>

          <div className="status-right">
            {status && status.profiles.length > 0 && (
              <select
                className="select-input profile-select"
                disabled={checking}
                value={selectedUid}
                onChange={(e) => setSelectedUid(e.target.value)}
                title="选择要检测的订阅（与 Clash 订阅页一致，最新添加排最前）"
              >
                {status.profiles.map((p) => {
                  const checkedSuffix = p.last_checked_at
                    ? ` · ${formatCheckedStamp(p.last_checked_at)} ${p.last_check_kind ?? "已测"}`
                    : "";
                  return (
                    <option key={p.uid} value={p.uid}>
                      {p.name} ({formatRelativeUpdated(p.updated)}
                      {checkedSuffix})
                    </option>
                  );
                })}
              </select>
            )}
            <button
              className="icon-btn"
              title="刷新状态"
              onClick={() => void refreshStatus()}
              disabled={checking}
            >
              ↻
            </button>
          </div>
        </div>

        {status && status.installed && !status.clash_running && (
          <div className="action-banner">
            <button className="btn btn-secondary btn-sm" onClick={() => void handleLaunchVerge()}>
              启动 Clash Verge Rev
            </button>
          </div>
        )}

        {status && status.clash_running && !status.controller_connected && !pendingRestart && (
          <div className="action-banner">
            <button
              className="btn btn-warn btn-full"
              onClick={() => void handleEnableController()}
            >
              一键开启外部控制器
            </button>
          </div>
        )}

        {pendingRestart && !status?.controller_connected && (
          <div className="confirm-bar">
            <span>配置已写入，是否立即重启 Clash Verge 生效？（约断网 2 秒）</span>
            <button className="btn btn-primary btn-sm" onClick={() => void handleRestartVerge()}>
              立即重启生效
            </button>
          </div>
        )}
      </section>

      {/* 2. 核心操作区：立即检测 + 清除标签 + 恢复标签 */}
      <section className="card">
        {!checking ? (
          <div className="action-row">
            <button
              className="btn btn-primary btn-grow"
              disabled={!status?.controller_connected || !selectedProfile}
              onClick={() => void handleStartCheck()}
            >
              {selectedProfile && !selectedProfile.is_active
                ? `检测「${selectedProfile.name}」并同步`
                : "立即检测并同步到 Clash"}
            </button>
            <button
              className="btn btn-ghost btn-compact"
              disabled={!status?.controller_connected || !selectedProfile}
              onClick={() => void handleClearTags()}
              title="清除所选订阅的节点标签（本地会自动保留备份）"
            >
              清除标签
            </button>
            <button
              className="btn btn-ghost btn-compact"
              disabled={!status?.controller_connected || !selectedProfile?.has_backup}
              onClick={() => void handleRestoreTags()}
              title={
                selectedProfile?.has_backup
                  ? "从本地备份一键恢复上次测好的节点标签"
                  : "当前订阅暂无可恢复的本地备份"
              }
            >
              恢复标签
            </button>
          </div>
        ) : (
          <div className="progress-box">
            <div className="progress-top">
              <span className="progress-title">
                {progress?.stage === "syncing"
                  ? "正在同步至 Clash Verge..."
                  : `正在检测 ${progress?.done ?? 0} / ${progress?.total ?? 0}`}
              </span>
              <button className="btn btn-danger btn-xs" onClick={() => void handleStopCheck()}>
                停止
              </button>
            </div>
            <div className="progress-track">
              <div className="progress-fill" style={{ width: `${pct}%` }} />
            </div>
            <div className="progress-sub">
              <span className="ellipsis">{progress?.current_node}</span>
              {progress?.last_tag && <span className="tag-preview">{progress.last_tag}</span>}
            </div>
          </div>
        )}
      </section>

      {/* 3. 上次检测简报（5 格统计，悬停看场景区分 + 底部 2 行紧凑格式/球色图例） */}
      <section className="card report-card">
        <div className="card-head">
          <span className="card-title">
            上次检测简报{report?.profile_name ? ` · ${report.profile_name}` : ""}
          </span>
          <span className="card-meta">
            {report
              ? `${report.finished_at} · 耗时 ${formatDuration(report.duration_secs)}`
              : "暂无记录"}
          </span>
        </div>

        <div className="stats-grid">
          {STAT_META.map((item, idx) => (
            <div
              key={item.key}
              className="stat-item"
              onMouseEnter={() => setHoveredStat(idx)}
              onMouseLeave={() => setHoveredStat(null)}
            >
              <div className="stat-num">{report ? report[item.key] : "—"}</div>
              <div className="stat-label">{item.label}</div>

              {hoveredStat === idx && (
                <div
                  className={`stat-tooltip ${
                    idx === 0 ? "tip-left" : idx === 4 ? "tip-right" : "tip-center"
                  }`}
                >
                  <div className="tip-title">{item.tipTitle}</div>
                  <div className="tip-desc">{item.tipDesc}</div>
                </div>
              )}
            </div>
          ))}
        </div>

        <div className="legend-inline">
          <div className="legend-line">
            <span className="legend-key">格式</span>
            <span>原节点名 |✓或实际落地地址|节点纯净度 越低越好 |场景标签</span>
          </div>
          <div className="legend-line">
            <span className="legend-key">球色</span>
            <span>🔵0-15 极纯 · 🟢16-30 纯净 · 🟡31-50 一般 · 🟠51-70 偏脏 · 🔴71+ 高危 · ⚪✕失败（超时不等于不能用）</span>
          </div>
        </div>
      </section>

      {/* 4. 极简设置区 */}
      {settings && (
        <section className="card settings-card">
          {/* 测速源：IPPure 与 Ping0 双勾选框 + 双球顺序说明 */}
          <div className="setting-row">
            <div className="setting-info">
              <div className="setting-label">测速源</div>
              <div className="setting-hint">双球时：前面是 IPPure，后面是 Ping0</div>
            </div>
            <div className="source-checks">
              <label className="source-check">
                <input
                  type="checkbox"
                  disabled={checking}
                  checked={ippureChecked}
                  onChange={() => toggleSource("ippure")}
                />
                <span>IPPure</span>
              </label>
              <label className="source-check">
                <input
                  type="checkbox"
                  disabled={checking}
                  checked={ping0Checked}
                  onChange={() => toggleSource("ping0")}
                />
                <span>Ping0</span>
              </label>
            </div>
          </div>

          <div className="divider" />

          {/* 定时自动检测 */}
          <div className="setting-row">
            <div className="setting-info">
              <div className="setting-label">定时自动检测</div>
              <div className="setting-hint">系统定时静默唤醒，测完通知后彻底退出（0 常驻）</div>
            </div>
            <label className="switch">
              <input
                type="checkbox"
                disabled={checking}
                checked={settings.schedule_enabled}
                onChange={(e) =>
                  void persistSettings({
                    ...settings,
                    schedule_enabled: e.target.checked,
                  })
                }
              />
              <span className="slider" />
            </label>
          </div>

          {settings.schedule_enabled && (
            <div className="sub-row">
              <select
                className="select-input"
                disabled={checking}
                value={settings.schedule_period}
                onChange={(e) =>
                  void persistSettings({
                    ...settings,
                    schedule_period: e.target.value as SchedulePeriod,
                  })
                }
              >
                <option value="daily">每天</option>
                <option value="every_3_days">每三天</option>
                <option value="weekly">每一周</option>
              </select>

              <input
                className="text-input time-input"
                type="text"
                inputMode="numeric"
                maxLength={5}
                value={timeInput}
                disabled={checking}
                placeholder="HH:mm"
                onChange={(e) => handleTimeChange(e.target.value)}
                onBlur={() => void commitTime(timeInput)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    void commitTime(timeInput);
                  }
                }}
              />

              <button
                type="button"
                className="link-btn"
                onClick={() => void handleTestNotification()}
              >
                测试通知
              </button>
            </div>
          )}

          <div className="divider" />

          {/* 防风控保护 */}
          <div className="setting-row">
            <div className="setting-info">
              <div className="setting-label">测速时禁止敏感应用联网</div>
              <div className="setting-hint">已默认隔离测速端口不切全局；开启此项追加禁网双保险</div>
            </div>
            <label className="switch">
              <input
                type="checkbox"
                disabled={checking}
                checked={settings.block_sensitive}
                onChange={(e) =>
                  void persistSettings({
                    ...settings,
                    block_sensitive: e.target.checked,
                  })
                }
              />
              <span className="slider" />
            </label>
          </div>

          {settings.block_sensitive && (
            <div className="sub-row" ref={groupsBoxRef}>
              <div className="multi-dropdown">
                <button
                  type="button"
                  className="select-input multi-trigger"
                  disabled={checking}
                  onClick={() => setGroupsOpen((v) => !v)}
                >
                  <span>
                    已选 {settings.blocked_groups.length} / {groups.length} 组敏感服务
                  </span>
                  <span>▾</span>
                </button>
                {groupsOpen && (
                  <div className="dropdown-menu groups-menu">
                    <div className="groups-toolbar">
                      <button
                        type="button"
                        className="link-btn"
                        onClick={() =>
                          void persistSettings(
                            { ...settings, blocked_groups: groups.map((g) => g.id) },
                            true,
                          )
                        }
                      >
                        全选
                      </button>
                      <button
                        type="button"
                        className="link-btn"
                        onClick={() =>
                          void persistSettings(
                            {
                              ...settings,
                              blocked_groups: groups
                                .map((g) => g.id)
                                .filter((id) => id !== "Google" && id !== "Gemini"),
                            },
                            true,
                          )
                        }
                      >
                        排除 Google/Gemini
                      </button>
                      <button
                        type="button"
                        className="link-btn"
                        onClick={() =>
                          void persistSettings({ ...settings, blocked_groups: [] }, true)
                        }
                      >
                        清空
                      </button>
                    </div>
                    {groupedSensitive.map(([cat, list]) => (
                      <div key={cat} className="group-section">
                        <div className="group-cat">{cat}</div>
                        <div className="group-grid">
                          {list.map((g) => (
                            <label key={g.id} className="group-opt">
                              <input
                                type="checkbox"
                                checked={settings.blocked_groups.includes(g.id)}
                                onChange={() => void toggleGroup(g.id)}
                              />
                              <span>{g.name}</span>
                            </label>
                          ))}
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          )}
        </section>
      )}

      {toast && <div className={`toast toast-${toast.kind}`}>{toast.text}</div>}

      <footer className="app-footer">
        <button
          type="button"
          className={`footer-link version-link ${updateInfo?.has_update ? "has-update" : ""}`}
          onClick={() =>
            void invoke("open_external_url", {
              url: updateInfo?.target_url ?? "https://github.com/annkqb/clash-verge-purity",
            })
          }
          title={
            updateInfo?.has_update
              ? `发现新版本 ${updateInfo.latest_version}，点击前往 GitHub 下载`
              : "点击前往 GitHub 仓库"
          }
        >
          v{updateInfo?.current_version ?? "0.2.0"}
          {updateInfo?.has_update ? "（可更新）" : ""}
        </button>

        <button
          type="button"
          className="footer-link"
          onClick={() => void invoke("open_log_dir")}
        >
          打开日志目录
        </button>
      </footer>
    </main>
  );
}
