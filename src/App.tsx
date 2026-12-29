import { useEffect, useState } from "react";
import { useCmd } from "./cmd";
import type { ConnInfo } from "./types";
import Shell from "./components/Shell";
import Dashboard from "./views/Dashboard";
import Workspace from "./views/Workspace";

export default function App() {
  const [dark, setDark] = useState(() => localStorage.getItem("theme") ? localStorage.getItem("theme") === "dark" : false);
  const [conn, setConn] = useState<ConnInfo | null>(null);
  const [startForm, setStartForm] = useState(false);
  useEffect(() => { document.documentElement.classList.toggle("dark", dark); localStorage.setItem("theme", dark ? "dark" : "light"); }, [dark]);
  useCmd((c) => {
    if (c === "new-connection" && conn) { setStartForm(true); setConn(null); }
    if (c === "back") setConn(null);
  });
  return (
    <Shell title={conn ? `${conn.name} - Rust DB` : "Rust DB Manager"} onTheme={() => setDark((d) => !d)}
      status={conn ? <><span>{conn.name}</span><span>{conn.version.split(/[\s(]/)[0]}</span></> : <span>Not connected</span>}>
      {conn
        ? <Workspace key={conn.id} conn={conn} onBack={() => setConn(null)} />
        : <Dashboard startWithForm={startForm} onFormShown={() => setStartForm(false)} onOpen={setConn} />}
    </Shell>
  );
}
