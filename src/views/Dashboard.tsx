import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Plus, RefreshCw, Search, Radar, Lock, FileSearch } from "lucide-react";
import { useCmd } from "../cmd";
import { api, errText } from "../api";
import type { ConnInfo, ConnectionConfig, Discovered } from "../types";
import { Confirm, ENGINES, EngineIcon, Menu, Spinner, useToast } from "../components/ui";
import ConnectionForm, { blankConfig } from "./ConnectionForm";

export default function Dashboard({ onOpen, startWithForm, onFormShown }: { onOpen: (c: ConnInfo) => void; startWithForm?: boolean; onFormShown?: () => void }) {
  const toast = useToast();
  const [saved, setSaved] = useState<ConnectionConfig[]>([]);
  const [active, setActive] = useState<ConnInfo[]>([]);
  const [found, setFound] = useState<Discovered[]>([]);
  const [scanning, setScanning] = useState(false);
  const [q, setQ] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [form, setForm] = useState<ConnectionConfig | null>(null);
  const [del, setDel] = useState<ConnectionConfig | null>(null);
  const search = useRef<HTMLInputElement>(null);
  useEffect(() => { if (startWithForm) { setForm(blankConfig()); onFormShown?.(); } }, [startWithForm]); // eslint-disable-line

  const reload = useCallback(async () => { setSaved(await api.connections()); setActive(await api.active()); }, []);
  const scan = useCallback(async (files = false) => {
    setScanning(true);
    try { const d = await api.discover(files); setFound((prev) => files ? [...d] : [...d, ...prev.filter((p) => p.engine === "sqlite")]); }
    catch (e) { toast("err", errText(e)); } finally { setScanning(false); }
  }, [toast]);
  useEffect(() => { reload().catch((e) => toast("err", errText(e))); scan(); }, [reload, scan, toast]);
  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === "k") { e.preventDefault(); search.current?.focus(); }
    };
    window.addEventListener("keydown", h); return () => window.removeEventListener("keydown", h);
  }, []);

  useCmd((c) => { if (c === "new-connection") setForm(blankConfig()); if (c === "rescan") scan(false); if (c === "refresh") { reload(); scan(false); } });
  const match = (s: string) => s.toLowerCase().includes(q.toLowerCase());
  const activeIds = new Set(active.map((a) => a.id));
  const savedKeys = new Set(saved.map((s) => `${s.engine}|${s.host}|${s.port}|${s.path}`));
  const fresh = useMemo(() => found.filter((d) => !savedKeys.has(`${d.engine}|${d.host === "127.0.0.1" ? "127.0.0.1" : d.host}|${d.port}|${d.path ?? ""}`) && match(`${d.name} ${d.engine} ${d.port}`)), [found, saved, q]); // eslint-disable-line
  const savedShown = saved.filter((s) => match(`${s.name} ${s.engine} ${s.host} ${s.port}`));

  const connect = async (c: ConnectionConfig) => {
    setBusy(c.id);
    try { const info = await api.connect(c.id); await reload(); onOpen(info); }
    catch (e) {
      toast("err", errText(e));
      if ((e as { kind?: string }).kind === "auth") setForm(c);
    } finally { setBusy(null); }
  };
  const fromDiscovered = (d: Discovered): ConnectionConfig => ({ ...blankConfig(d.engine), name: d.engine === "sqlite" ? d.name : "", host: d.host || "127.0.0.1", port: d.port, path: d.path ?? "" });

  return (
    <div className="flex h-full flex-col">
      <header data-tauri-drag-region className="flex items-center gap-3 border-b border-line bg-bg px-3 py-1.5">
        <div data-tauri-drag-region className="text-[13px] font-semibold">Rust DB</div>
        <div className="relative mx-auto w-full max-w-md">
          <Search size={14} className="absolute left-3 top-1/2 -translate-y-1/2 text-muted" />
          <input ref={search} className="input !pl-8" placeholder="Search connections   ⌘K" value={q} onChange={(e) => setQ(e.target.value)} />
        </div>
        <button className="btn" onClick={() => setForm(blankConfig())}><Plus size={14} />New</button>
      </header>

      <main className="flex-1 overflow-auto">
        <Hero onNew={() => setForm(blankConfig())} onScan={() => scan(false)} count={found.length} />
        <div className="space-y-8 px-6 py-5">
        {active.length > 0 && (
          <Section title="Active connections">
            {active.filter((a) => match(a.name)).map((a) => (
              <Card key={a.id} engine={a.engine} name={a.name} sub={ENGINES[a.engine].label} status="on" version={a.version} readOnly={a.read_only}
                action={<button className="btn btn-primary" onClick={() => onOpen(a)}>Open</button>}
                menu={[{ label: "Disconnect", onClick: async () => { await api.disconnect(a.id); await reload(); } }]} />
            ))}
          </Section>
        )}

        <Section title="Discovered on this Mac" right={<>
          <button className="btn btn-ghost" onClick={() => scan(true)} disabled={scanning} title="Looks in Desktop, Documents and Downloads (macOS may ask permission)"><FileSearch size={14} />Find SQLite files</button>
          <button className="btn btn-ghost" onClick={() => scan(false)} disabled={scanning}>{scanning ? <Spinner /> : <RefreshCw size={14} />}Rescan</button></>}>
          {fresh.map((d) => (
            <Card key={d.id} engine={d.engine} name={d.name} sub={d.engine === "sqlite" ? d.path ?? "" : `${d.host}:${d.port}`} status="found" version={d.version} chips={d.sources}
              action={<button className="btn btn-primary" onClick={() => setForm(fromDiscovered(d))}>Add</button>} />
          ))}
          {!fresh.length && <Empty icon={<Radar size={18} />} text={scanning ? "Scanning local servers…" : "No new servers found. Servers are verified by protocol probe; nothing is authenticated."} />}
        </Section>

        <Section title="Saved connections">
          {savedShown.map((c) => (
            <Card key={c.id} engine={c.engine} name={c.name} sub={c.engine === "sqlite" ? c.path : `${c.host}:${c.port}`} status={activeIds.has(c.id) ? "on" : "off"} readOnly={c.read_only}
              action={<button className="btn btn-primary" onClick={() => connect(c)} disabled={busy === c.id}>{busy === c.id && <Spinner />}Connect</button>}
              menu={[{ label: "Edit…", onClick: () => setForm(c) }, { label: "Duplicate", onClick: () => setForm({ ...c, id: crypto.randomUUID(), name: c.name + " copy", has_password: false }) }, "sep", { label: "Delete…", danger: true, onClick: () => setDel(c) }]} />
          ))}
          <button onClick={() => setForm(blankConfig())} className="card grid min-h-[132px] place-items-center border-dashed text-muted hover:text-text">
            <div className="flex flex-col items-center gap-1.5"><Plus size={22} /><span>Add connection</span></div>
          </button>
        </Section>
        </div>
      </main>

      {form && <ConnectionForm initial={form} onClose={() => setForm(null)} onSaved={async () => { setForm(null); await reload(); }} />}
      {del && <Confirm title="Delete connection" confirmLabel="Delete" body={<>Remove <b>{del.name}</b> and its saved password? The database itself is not touched.</>}
        onClose={() => setDel(null)} onConfirm={async () => { await api.remove(del.id); setDel(null); await reload(); }} />}
    </div>
  );
}

const TAGS = ["PostgreSQL", "MySQL", "MariaDB", "SQLite", "Redis", "MongoDB"];
function useTypewriter(words: string[]) {
  const [txt, setTxt] = useState("");
  useEffect(() => {
    let w = 0, i = 0, del = false, t: number;
    const tick = () => {
      const word = words[w];
      i += del ? -1 : 1;
      setTxt(word.slice(0, i));
      let wait = del ? 45 : 90;
      if (!del && i === word.length) { del = true; wait = 1400; }
      else if (del && i === 0) { del = false; w = (w + 1) % words.length; wait = 300; }
      t = window.setTimeout(tick, wait);
    };
    t = window.setTimeout(tick, 600);
    return () => clearTimeout(t);
  }, []); // eslint-disable-line
  return txt;
}
function Hero({ onNew, onScan, count }: { onNew: () => void; onScan: () => void; count: number }) {
  const typed = useTypewriter(TAGS);
  return (
    <section className="hero">
      <div className="hero-tiles" aria-hidden><i /><i /><i /><i /><i /><i /></div>
      <div className="relative z-10 px-8 py-9">
        <div className="hero-kicker">NATIVE · FAST · LOCAL</div>
        <h1 className="hero-title" aria-label="Rust DB Manager">
          {"Rust DB Manager".split("").map((ch, i) => <span key={i} style={{ animationDelay: `${i * 55}ms` }}>{ch === " " ? "\u00a0" : ch}</span>)}
        </h1>
        <p className="hero-sub">One small, fast window for <b className="hero-type">{typed}</b><span className="hero-caret" /></p>
        <div className="mt-5 flex items-center gap-2">
          <button className="hero-btn hero-btn-main" onClick={onNew}><Plus size={14} />New connection</button>
          <button className="hero-btn" onClick={onScan}><RefreshCw size={14} />Scan this Mac{count ? ` (${count} found)` : ""}</button>
        </div>
      </div>
    </section>
  );
}

function Section({ title, right, children }: { title: string; right?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section>
      <div className="mb-3 flex items-center justify-between"><h2 className="text-[15px] font-light text-text">{title}</h2><div className="flex gap-1">{right}</div></div>
      <div className="grid grid-cols-[repeat(auto-fill,minmax(290px,1fr))] gap-4">{children}</div>
    </section>
  );
}
function Empty({ icon, text }: { icon: React.ReactNode; text: string }) {
  return <div className="col-span-full flex items-center gap-2 text-muted">{icon}{text}</div>;
}
function Card({ engine, name, sub, status, version, chips, readOnly, action, menu }: { engine: ConnInfo["engine"]; name: string; sub: string; status: "on" | "off" | "found"; version?: string | null; chips?: string[]; readOnly?: boolean; action: React.ReactNode; menu?: React.ComponentProps<typeof Menu>["items"] }) {
  const dot = status === "on" ? "bg-ok" : status === "found" ? "bg-warn" : "bg-muted/50";
  return (
    <div className="card flex flex-col gap-3 p-4">
      <div className="flex items-start gap-3">
        <EngineIcon engine={engine} />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5"><span className={`h-2 w-2 shrink-0 rounded-full ${dot}`} /><div className="truncate text-[14px] font-semibold">{name}</div></div>
          <div className="mono truncate text-muted" title={sub}>{sub}</div>
        </div>
        {menu && <Menu items={menu} />}
      </div>
      <div className="flex min-h-[22px] flex-wrap items-center gap-1.5">
        <span className="chip">{ENGINES[engine].label}</span>
        {version && <span className="chip">v{version.replace(/^v/i, "").split(/[\s-]/)[0]}</span>}
        {readOnly && <span className="chip"><Lock size={10} />read-only</span>}
        {chips?.slice(0, 3).map((c) => <span key={c} className="chip max-w-[200px] truncate">{c}</span>)}
      </div>
      <div className="mt-auto flex items-center justify-between"><span className="text-[11px] text-muted">{status === "on" ? "Connected" : status === "found" ? "Detected" : "Not connected"}</span>{action}</div>
    </div>
  );
}
