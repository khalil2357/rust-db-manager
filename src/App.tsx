import { useEffect, useState } from "react";
import type { ConnInfo } from "./types";
import Dashboard from "./views/Dashboard";
import Workspace from "./views/Workspace";

export default function App() {
  const [dark, setDark] = useState(() => localStorage.getItem("theme") ? localStorage.getItem("theme") === "dark" : window.matchMedia("(prefers-color-scheme: dark)").matches);
  const [conn, setConn] = useState<ConnInfo | null>(null);
  useEffect(() => { document.documentElement.classList.toggle("dark", dark); localStorage.setItem("theme", dark ? "dark" : "light"); }, [dark]);
  return conn
    ? <Workspace key={conn.id} conn={conn} onBack={() => setConn(null)} />
    : <Dashboard dark={dark} toggleTheme={() => setDark(!dark)} onOpen={setConn} />;
}
