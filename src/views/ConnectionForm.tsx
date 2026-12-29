import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Check, FolderOpen, Lock, PlugZap } from "lucide-react";
import { api, errText, type ConnInput } from "../api";
import type { ConnectionConfig, Engine } from "../types";
import { ENGINES, EngineIcon, Field, Modal, Spinner, useToast } from "../components/ui";

const PORTS: Record<Engine, number> = { postgres: 5432, mysql: 3306, mariadb: 3306, sqlite: 0, redis: 6379, mongodb: 27017 };
const USERS: Record<Engine, string> = { postgres: "postgres", mysql: "root", mariadb: "root", sqlite: "", redis: "", mongodb: "" };

export function blankConfig(engine: Engine = "postgres"): ConnectionConfig {
  return { id: crypto.randomUUID(), name: "", engine, host: "127.0.0.1", port: PORTS[engine], username: USERS[engine], database: "", path: "", read_only: false, has_password: false };
}

export default function ConnectionForm({ initial, onClose, onSaved }: { initial: ConnectionConfig; onClose: () => void; onSaved: (c: ConnectionConfig) => void }) {
  const toast = useToast();
  const [c, setC] = useState(initial);
  const [pw, setPw] = useState("");
  const [clearPw, setClearPw] = useState(false);
  const [busy, setBusy] = useState<"" | "test" | "save">("");
  const [test, setTest] = useState<{ ok: boolean; text: string } | null>(null);
  const [warned, setWarned] = useState(false);
  const set = <K extends keyof ConnectionConfig>(k: K, v: ConnectionConfig[K]) => { setC((p) => ({ ...p, [k]: v })); setTest(null); setWarned(false); };
  const isNew = !initial.name;

  const switchEngine = (e: Engine) => setC((p) => ({ ...p, engine: e, port: p.port === PORTS[p.engine] ? PORTS[e] : p.port, username: p.username === USERS[p.engine] ? USERS[e] : p.username }));
  const payload = (): ConnInput => ({ ...c, name: c.name.trim() || `${ENGINES[c.engine].label} ${c.engine === "sqlite" ? c.path.split("/").pop() : c.host + ":" + c.port}`, password: clearPw ? "" : pw || null });

  const doTest = async () => {
    setBusy("test"); setTest(null);
    try { const r = await api.test(payload()); setTest({ ok: true, text: `Connected · ${r.version} · ${r.ms} ms` }); }
    catch (e) { setTest({ ok: false, text: errText(e) }); } finally { setBusy(""); }
  };
  const doSave = async () => {
    setBusy("save");
    try {
      // test-before-save: a failing connection needs a second, deliberate Save
      if (!test?.ok && !warned) {
        try { await api.test(payload()); }
        catch (e) { setTest({ ok: false, text: errText(e) + " — press Save again to keep it anyway." }); setWarned(true); return; }
      }
      const saved = await api.save(payload());
      toast("ok", `Saved “${saved.name}”`); onSaved(saved);
    } catch (e) { toast("err", errText(e)); } finally { setBusy(""); }
  };

  return (
    <Modal title={isNew ? "New connection" : "Edit connection"} onClose={onClose} width={560}
      footer={<>
        <button className="btn" onClick={doTest} disabled={!!busy}>{busy === "test" ? <Spinner /> : <PlugZap size={14} />}Test</button>
        <div className="flex-1" />
        <button className="btn" onClick={onClose}>Cancel</button>
        <button className="btn btn-primary" onClick={doSave} disabled={!!busy}>{busy === "save" && <Spinner />}Save</button></>}>
      <div className="space-y-4">
        <div className="grid grid-cols-6 gap-2">
          {(Object.keys(ENGINES) as Engine[]).map((e) => (
            <button key={e} onClick={() => switchEngine(e)} className={`flex flex-col items-center gap-1.5 rounded-xl border p-2 text-[11px] ${c.engine === e ? "border-accent bg-accent/10" : "border-line hover:bg-panel2"}`}>
              <EngineIcon engine={e} size={28} />{ENGINES[e].label.split(" ")[0]}
            </button>
          ))}
        </div>
        <Field label="Name"><input className="input" value={c.name} placeholder="My database" onChange={(e) => set("name", e.target.value)} autoFocus /></Field>
        {c.engine === "sqlite" ? (
          <Field label="Database file">
            <div className="flex gap-2"><input className="input mono" value={c.path} onChange={(e) => set("path", e.target.value)} placeholder="/path/to/file.sqlite" />
              <button className="btn" onClick={async () => { const p = await open({ multiple: false, filters: [{ name: "SQLite", extensions: ["db", "sqlite", "sqlite3", "db3"] }, { name: "All", extensions: ["*"] }] }); if (typeof p === "string") set("path", p); }}><FolderOpen size={14} />Browse</button></div>
          </Field>
        ) : (
          <>
            <div className="grid grid-cols-[1fr_110px] gap-3">
              <Field label="Host"><input className="input mono" value={c.host} onChange={(e) => set("host", e.target.value)} /></Field>
              <Field label="Port"><input className="input mono" type="number" value={c.port || ""} onChange={(e) => set("port", Number(e.target.value))} /></Field>
            </div>
            <div className="grid grid-cols-2 gap-3">
              <Field label="User"><input className="input" value={c.username} onChange={(e) => set("username", e.target.value)} autoComplete="off" /></Field>
              <Field label="Password" hint="Saved locally (user-only file). Never logged.">
                <input className="input" type="password" value={pw} autoComplete="new-password" disabled={clearPw}
                  placeholder={c.has_password ? "•••••••• (saved — leave blank to keep)" : ""} onChange={(e) => { setPw(e.target.value); setTest(null); }} />
              </Field>
            </div>
            {c.has_password && <label className="flex items-center gap-2 text-muted"><input type="checkbox" checked={clearPw} onChange={(e) => setClearPw(e.target.checked)} />Remove saved password</label>}
            <Field label={c.engine === "redis" ? "Database number (optional)" : c.engine === "mongodb" ? "Auth database (default admin)" : "Database (optional)"}>
              <input className="input mono" value={c.database} onChange={(e) => set("database", e.target.value)} />
            </Field>
          </>
        )}
        <label className="flex items-center gap-2"><input type="checkbox" checked={c.read_only} onChange={(e) => set("read_only", e.target.checked)} />
          <Lock size={13} className="text-muted" />Read-only connection <span className="text-muted">(enforced at session level where the engine supports it)</span></label>
        {test && <div className={`flex items-start gap-2 rounded-lg px-3 py-2 ${test.ok ? "bg-ok/10 text-ok" : "bg-danger/10 text-danger"}`}>{test.ok && <Check size={15} className="mt-0.5" />}<span className="select-text break-words">{test.text}</span></div>}
      </div>
    </Modal>
  );
}
