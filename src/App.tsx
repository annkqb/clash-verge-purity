import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type SourceMode = "ippure" | "both";
type SchedulePeriod = "daily" | "every_3_days" | "weekly";

interface AppSettings {
  source: SourceMode;
  schedule_enabled: boolean;
  schedule_period: SchedulePeriod;
  schedule_time: string;
  block_sensitive: boolean;
  blocked_groups: string[];
}

interface VergeStatus {
  installed: boolean;
  clash_running: boolean;
  controller_enabled: boolean;
  controller_connected: boolean;
  api_url: string;
  profile_name: string;
  node_count: number;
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

const TIME_PRESETS = [
  "00:00",
  "02:00",
  "03:00",
  "03:50",
  "05:00",
  "08:00",
  "12:00",
  "18:00",
  "22:00",
  "23:30",
];

function formatDuration(secs: number): string {
  if (secs < 60) return `${secs} 秒`;
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return s > 0 ? `${m} 分 ${s} 秒` : `${m} 分钟`;
}

export default function App() {
  const [status, setStatus] = useState<VergeStatus | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [report, setReport] = useState<LastReport | null>(null);
  const [groups, setGroups] = useState<SensitiveGroup[]>([]);

  const [checking, setChecking] = useState(false);
  const [progress, setProgress] = useState<ProgressEvent | null>(null);
  const [toast, setToast] = useState<{ text: string; kind: "info" | "ok" | "err" } | null>(null);
  const [pendingRestart, setPendingRestart] = useState(false);

  // 可输入 + 可下拉选择的时间控件状态
  const [timeInput, setTimeInput] = useState("03:50");
  const [timeOpen, setTimeOpen] = useState(false);
  const timeBoxRef = useRef<HTMLDivElement>(null);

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
      const [cfg, rep, grps] = await Promise.all([
        invoke<AppSettings>("get_settings"),
        invoke<LastReport | null>("get_last_report"),
        invoke<SensitiveGroup[]>("get_sensitive_groups"),
      ]);
      setSettings(cfg);
      setTimeInput(cfg.schedule_time);
      setReport(rep);
      setGroups(grps);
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

  // 点击外部自动收起时间/敏感服务下拉栏
  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (timeBoxRef.current && !timeBoxRef.current.contains(e.target as Node)) {
        setTimeOpen(false);
      }
      if (groupsBoxRef.current && !groupsBoxRef.current.contains(e.target as Node)) {
        setGroupsOpen(false);
      }
    };
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, []);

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
      total: status?.node_count ?? 0,
      current_node: "正在准备隔离测速通道...",
      last_tag: "",
      stage: "preparing",
    });
    setToast(null);
    try {
      const rep = await invoke<LastReport>("start_check");
      setReport(rep);
      showToast(`检测完成并已自动同步至 Clash Verge（共 ${rep.total} 节点）`, "ok");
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
      const msg = await invoke<string>("clear_tags");
      showToast(msg, "ok");
      await refreshStatus();
    } catch (e) {
      showToast(String(e), "err");
    }
  };

  const commitTime = async (val: string) => {
    if (!settings) return;
    const trimmed = val.trim();
    if (!/^\d{1,2}:\d{2}$/.test(trimmed)) {
      showToast("时间格式应为 HH:MM（例如 03:50）", "err");
      setTimeInput(settings.schedule_time);
      return;
    }
    const [h, m] = trimmed.split(":").map(Number);
    if (h > 23 || m > 59) {
      showToast("时间需在 00:00 至 23:59 之间", "err");
      setTimeInput(settings.schedule_time);
      return;
    }
    const normalized = `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}`;
    setTimeInput(normalized);
    await persistSettings({ ...settings, schedule_time: normalized });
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

  return (
    <main className="app-shell">
      {/* 1. 顶部 Clash Verge 状态卡片 */}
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
              {status ? status.message : "正在检测 Clash Verge Rev 状态..."}
            </span>
          </div>
          <button
            className="icon-btn"
            title="刷新状态"
            onClick={() => void refreshStatus()}
            disabled={checking}
          >
            ↻
          </button>
        </div>

        {/* 未运行 Clash Verge Rev */}
        {status && status.installed && !status.clash_running && (
          <div className="action-banner">
            <button className="btn btn-secondary btn-sm" onClick={() => void handleLaunchVerge()}>
              启动 Clash Verge Rev
            </button>
          </div>
        )}

        {/* 运行中但未开启外部控制器 */}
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

        {/* 轻确认自动重启提示 */}
        {pendingRestart && !status?.controller_connected && (
          <div className="confirm-bar">
            <span>配置已写入，是否立即重启 Clash Verge 生效？（约断网 2 秒）</span>
            <button className="btn btn-primary btn-sm" onClick={() => void handleRestartVerge()}>
              立即重启生效
            </button>
          </div>
        )}
      </section>

      {/* 2. 核心操作区（默认一律全量检测） */}
      <section className="card">
        {!checking ? (
          <div className="action-row">
            <button
              className="btn btn-primary btn-grow"
              disabled={!status?.controller_connected}
              onClick={() => void handleStartCheck()}
            >
              立即检测并同步到 Clash
            </button>
            <button
              className="btn btn-ghost"
              disabled={!status?.controller_connected}
              onClick={() => void handleClearTags()}
            >
              清除标签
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

      {/* 3. 上次检测简报（5 格客观属性统计，不含假地区） */}
      <section className="card">
        <div className="card-head">
          <span className="card-title">上次检测简报</span>
          <span className="card-meta">
            {report
              ? `${report.finished_at} · 耗时 ${formatDuration(report.duration_secs)}`
              : "暂无记录"}
          </span>
        </div>
        <div className="stats-grid">
          <div className="stat-item">
            <div className="stat-num">{report?.residential_native ?? "—"}</div>
            <div className="stat-label">🟢 住宅原生</div>
          </div>
          <div className="stat-item">
            <div className="stat-num">{report?.residential_broadcast ?? "—"}</div>
            <div className="stat-label">🟡 住宅广播</div>
          </div>
          <div className="stat-item">
            <div className="stat-num">{report?.datacenter_native ?? "—"}</div>
            <div className="stat-label">🟠 机房原生</div>
          </div>
          <div className="stat-item">
            <div className="stat-num">{report?.datacenter_broadcast ?? "—"}</div>
            <div className="stat-label">🔴 机房广播</div>
          </div>
          <div className="stat-item">
            <div className="stat-num">{report?.timeout ?? "—"}</div>
            <div className="stat-label">⚪ 超时</div>
          </div>
        </div>
      </section>

      {/* 4. 极简设置区 */}
      {settings && (
        <section className="card settings-card">
          {/* 测速源下拉栏：仅 IPPure 极速在第一项且默认 */}
          <div className="setting-row">
            <div className="setting-info">
              <div className="setting-label">测速源</div>
              <div className="setting-hint">
                {settings.source === "ippure"
                  ? "单球极速（例：|✓|🔵4|🟢住宅原生）"
                  : "双球对照（例：|✓|🔵4 🔵10|🟢住宅原生）"}
              </div>
            </div>
            <select
              className="select-input"
              disabled={checking}
              value={settings.source}
              onChange={(e) =>
                void persistSettings({
                  ...settings,
                  source: e.target.value as SourceMode,
                })
              }
            >
              <option value="ippure">仅 IPPure 极速</option>
              <option value="both">IPPure + Ping0 双源</option>
            </select>
          </div>

          <div className="divider" />

          {/* 定时自动检测（平时 0 常驻，系统原生定时唤醒） */}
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

              {/* 可直接输入 + 可下拉选择的时间控件 */}
              <div className="combobox" ref={timeBoxRef}>
                <input
                  className="text-input time-input"
                  type="text"
                  value={timeInput}
                  disabled={checking}
                  placeholder="HH:MM"
                  onFocus={() => setTimeOpen(true)}
                  onChange={(e) => setTimeInput(e.target.value)}
                  onBlur={() => void commitTime(timeInput)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      setTimeOpen(false);
                      void commitTime(timeInput);
                    }
                  }}
                />
                <button
                  type="button"
                  className="combo-arrow"
                  disabled={checking}
                  onClick={() => setTimeOpen((v) => !v)}
                >
                  ▾
                </button>
                {timeOpen && (
                  <div className="dropdown-menu time-menu">
                    {TIME_PRESETS.map((t) => (
                      <button
                        type="button"
                        key={t}
                        className={`dropdown-item ${t === settings.schedule_time ? "active" : ""}`}
                        onMouseDown={(e) => {
                          e.preventDefault();
                          setTimeOpen(false);
                          void commitTime(t);
                        }}
                      >
                        {t}
                      </button>
                    ))}
                  </div>
                )}
              </div>

              <button
                type="button"
                className="link-btn"
                onClick={() => void invoke("test_notification")}
              >
                测试通知
              </button>
            </div>
          )}

          <div className="divider" />

          {/* 防风控：独立端口隔离始终开启 + 可选敏感服务禁网多选下拉栏（默认关） */}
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
        <span>v0.1.0</span>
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
