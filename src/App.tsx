import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export default function App() {
  const [status, setStatus] = useState("正在初始化...");

  useEffect(() => {
    invoke<string>("health_check")
      .then((res) => setStatus(res))
      .catch((err) => setStatus(String(err)));
  }, []);

  return (
    <main className="app-shell">
      <header className="app-header">
        <h1>Clash Verge Purity</h1>
        <p className="subtitle">{status}</p>
      </header>
    </main>
  );
}
