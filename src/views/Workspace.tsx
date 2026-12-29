import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Database, Eye, FileCode2, Filter as FilterIcon, Folder, Play, Plug, PlugZap, RefreshCw, Server, Table2, X } from "lucide-react";
import { api, errText } from "../api";
import { cmd, useCmd } from "../cmd";
import type { ConnInfo, DbInfo, ObjectInfo, Target } from "../types";
import { Confirm, ENGINES, fmtBytes, Menu, Spinner, useToast } from "../components/ui";
import Prompt from "../components/Prompt";
import NewTable from "./NewTable";
import SqlEditor from "./SqlEditor";
import TablePanel from "./TablePanel";

type Sel = { db: string; schema: string | null; name: string; kind: string };
type Doc = { id: string; kind: "sql" | "table"; title: string; sel?: Sel };
type Dlg = { t: "newDb" } | { t: "newSchema"; db: string } | { t: "newTable"; db: string; schema: string | null }
  | { t: "dropDb" | "flush"; db: string } | { t: "dropSchema"; db: string; schema: string }
  | { t: "dropTable" | "truncate" | "rename"; o: Sel };

const okey = (db: string, schema: string | null) => `${db}\u0001${schema ?? ""}`;
const FOLDER = "#dcb67a";

function Node({ depth, label, icon, open, onToggle, selected, onClick, onDouble, right, menu }: { depth: number; label: ReactNode; icon: ReactNode; open?: boolean; onToggle?: () => void; selected?: boolean; onClick?: () => void; onDouble?: () => void; right?: ReactNode; menu?: React.ComponentProps<typeof Menu>["items"] }) {
  return (
    <div className={`tree-row group ${selected ? "sel" : ""}`} style={{ paddingLeft: 4 + depth * 16 }} onClick={onClick} onDoubleClick={onDouble}>
      {onToggle ? <span className="xbox" onClick={(e) => { e.stopPropagation(); onToggle(); }}>{open ? "−" : "+"}</span> : <span className="w-[9px] shrink-0" />}
      {icon}<span className="min-w-0 flex-1 truncate">{label}</span>{right}
      {menu && <div className="opacity-0 group-hover:opacity-100"><Menu items={menu} /></div>}
    </div>
  );
}

export default function Workspace({ conn, onBack }: { conn: ConnInfo; onBack: () => void }) {
  const toast = useToast();
  const cap = conn.capabilities;
  const isKV = cap.editor_language === "redis";
  const [dbs, setDbs] = useState<DbInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [open, setOpen] = useState<Set<string>>(new Set(["root", "dbs"]));
  const [schemas, setSchemas] = useState<Record<string, string[]>>({});
  const [objs, setObjs] = useState<Record<string, ObjectInfo[]>>({});
  const [docs, setDocs] = useState<Doc[]>([{ id: "q1", kind: "sql", title: "SQLQuery1" }]);
  const [active, setActive] = useState("q1");
  const [qn, setQn] = useState(1);
  const [sqlDb, setSqlDb] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [showFilter, setShowFilter] = useState(false);
  const [pattern, setPattern] = useState("*");
  const [dlg, setDlg] = useState<Dlg | null>(null);
  const filterRef = useRef<HTMLInputElement>(null);

  const fail = useCallback((e: unknown) => toast("err", errText(e)), [toast]);
  const loadObjects = useCallback(async (db: string, schema: string | null, force = false) => {
    try { const o = await api.objects(conn.id, db, isKV ? pattern : schema, force); setObjs((p) => ({ ...p, [okey(db, schema)]: o })); } catch (e) { fail(e); }
  }, [conn.id, isKV, pattern, fail]);
  const loadDb = useCallback(async (db: string, force = false) => {
    try {
      if (cap.schemas) {
        const s = await api.schemas(conn.id, db); setSchemas((p) => ({ ...p, [db]: s }));
        const first = s.includes("public") ? "public" : s[0];
        if (first) { setOpen((p) => new Set(p).add(`sc:${okey(db, first)}`)); await loadObjects(db, first, force); }
      } else await loadObjects(db, null, force);
    } catch (e) { fail(e); }
  }, [cap.schemas, conn.id, loadObjects, fail]);
  const reloadDbs = useCallback(async () => {
    setLoading(true);
    try { const d = await api.databases(conn.id); setDbs(d); return d; } catch (e) { fail(e); return []; } finally { setLoading(false); }
  }, [conn.id, fail]);

  useEffect(() => {
    reloadDbs().then((d) => {
      const pref = d.length === 1 ? d[0] : d.find((x) => x.name !== "postgres" && x.name !== "0") ?? d[0];
      if (pref) { setSqlDb(pref.name); if (d.length === 1 || conn.engine === "sqlite") { setOpen((p) => new Set(p).add(`db:${pref.name}`)); loadDb(pref.name); } }
    });
  }, [conn.id]); // eslint-disable-line

  const toggle = (k: string, onOpen?: () => void) => setOpen((p) => { const n = new Set(p); if (n.has(k)) n.delete(k); else { n.add(k); onOpen?.(); } return n; });
  const refreshAll = async () => { const d = await reloadDbs(); for (const x of d) if (open.has(`db:${x.name}`)) await loadDb(x.name, true); };
  const target = (o: Sel): Target => ({ database: o.db, schema: o.schema, name: o.name });
  const act = async (op: Parameters<typeof api.admin>[1], msg: string, after?: () => void) => { try { await api.admin(conn.id, op); toast("ok", msg); setDlg(null); after?.(); await refreshAll(); } catch (e) { toast("err", errText(e)); } };
  const match = (n: string) => !filter || n.toLowerCase().includes(filter.toLowerCase());

  const newQuery = () => { const n = qn + 1; setQn(n); const d: Doc = { id: `q${n}`, kind: "sql", title: `SQLQuery${n}` }; setDocs((x) => [...x, d]); setActive(d.id); };
  const openTable = (s: Sel) => {
    const id = `t:${s.db}.${s.schema}.${s.name}`;
    setDocs((x) => (x.some((d) => d.id === id) ? x : [...x, { id, kind: "table", title: s.name, sel: s }]));
    setActive(id); setSqlDb(s.db);
  };
  const closeDoc = (id: string) => setDocs((x) => { const i = x.findIndex((d) => d.id === id); const n = x.filter((d) => d.id !== id); if (id === active) setActive(n[Math.max(0, i - 1)]?.id ?? ""); return n; });

  useCmd((c) => {
    if (c === "new-query") newQuery();
    if (c === "refresh") refreshAll();
    if (c === "close-tab" && active) closeDoc(active);
    if (c === "disconnect") { api.disconnect(conn.id).finally(onBack); }
    if (c === "back") onBack();
  });
  useEffect(() => {
    const h = (e: KeyboardEvent) => { if ((e.metaKey || e.ctrlKey) && e.key === "f") { e.preventDefault(); setShowFilter(true); setTimeout(() => filterRef.current?.focus(), 0); } };
    window.addEventListener("keydown", h); return () => window.removeEventListener("keydown", h);
  }, []);

  const objRow = (db: string, schema: string | null, o: ObjectInfo, depth: number) => {
    const s: Sel = { db, schema, name: o.name, kind: o.kind };
    const isActive = active === `t:${db}.${schema}.${o.name}`;
    return (
      <Node key={`${db}${schema}${o.name}`} depth={depth} selected={isActive} onClick={() => openTable(s)} label={o.name}
        icon={isKV ? <span className="chip !px-1 !text-[10px]">{o.kind}</span> : o.kind.includes("view") ? <Eye size={14} className="shrink-0 text-[#8b6bb0]" /> : <Table2 size={14} className="shrink-0 text-[#4a7fb5]" />}
        right={o.rows_estimate != null && !isKV && o.rows_estimate > 0 ? <span className="text-[10.5px] text-muted">{o.rows_estimate.toLocaleString()}</span> : undefined}
        menu={!conn.read_only && !isKV ? [{ label: "Rename…", onClick: () => setDlg({ t: "rename", o: s }) }, { label: "Truncate…", onClick: () => setDlg({ t: "truncate", o: s }), disabled: o.kind.includes("view") }, "sep", { label: "Drop…", danger: true, onClick: () => setDlg({ t: "dropTable", o: s }) }] : undefined} />
    );
  };
  const folder = (key: string, label: string, depth: number, kids: ReactNode, count?: number) => (
    <>
      <Node depth={depth} label={`${label}${count != null ? ` (${count})` : ""}`} open={open.has(key)} onToggle={() => toggle(key)} onClick={() => toggle(key)} icon={<Folder size={14} fill={FOLDER} color={FOLDER} className="shrink-0" />} />
      {open.has(key) && kids}
    </>
  );
  const objList = (db: string, schema: string | null, depth: number) => {
    const all = objs[okey(db, schema)];
    if (!all) return <div className="py-1" style={{ paddingLeft: 24 + depth * 16 }}><Spinner size={13} /></div>;
    const list = all.filter((o) => match(o.name));
    const tables = list.filter((o) => !o.kind.includes("view") && o.kind !== "foreign");
    const views = list.filter((o) => o.kind.includes("view") || o.kind === "foreign");
    const k = okey(db, schema);
    const tl = isKV ? "Keys" : cap.editor_language === "mongo" ? "Collections" : "Tables";
    return <>{folder(`tb:${k}`, tl, depth, tables.map((o) => objRow(db, schema, o, depth + 1)), tables.length)}
      {views.length > 0 && folder(`vw:${k}`, "Views", depth, views.map((o) => objRow(db, schema, o, depth + 1)), views.length)}</>;
  };
  const canCreateDb = cap.create_database && !conn.read_only;
  const canCreateTable = !conn.read_only && !isKV;
  const tree = useMemo(() => dbs.filter((d) => !filter || d.name.toLowerCase().includes(filter.toLowerCase()) || open.has(`db:${d.name}`)), [dbs, filter, open]);
  const activeDoc = docs.find((d) => d.id === active);
  const ver = `${ENGINES[conn.engine].label} ${conn.version.split(/[\s(]/)[0]}`;

  return (
    <div className="flex h-full flex-col">
      <div className="tbar">
        <button className="tbtn" title="Connections" onClick={onBack}><Plug size={15} />Connections</button>
        <button className="tbtn" title="Disconnect" onClick={() => cmd("disconnect")}><PlugZap size={15} />Disconnect</button>
        <span className="tsep" />
        <button className="tbtn" onClick={newQuery}><FileCode2 size={15} className="text-accent" />New Query</button>
        <span className="tsep" />
        <select className="input !w-52 !py-[1px]" value={sqlDb ?? ""} onChange={(e) => setSqlDb(e.target.value)} title="Active database">
          {dbs.map((d) => <option key={d.name} value={d.name}>{isKV ? `db${d.name}` : d.name}</option>)}
        </select>
        <button className="tbtn" onClick={() => cmd("execute")} disabled={activeDoc?.kind !== "sql"}><Play size={14} className="text-ok" fill="currentColor" />Execute</button>
        <span className="tsep" />
        <button className="tbtn" onClick={() => refreshAll()} title="Refresh"><RefreshCw size={14} />Refresh</button>
        <span className="flex-1" />
        {conn.read_only && <span className="chip !text-warn">Read-only</span>}
      </div>

      <div className="flex min-h-0 flex-1">
        <aside className="flex w-[270px] shrink-0 flex-col border-r border-line bg-panel">
          <div className="pane-title flex items-center justify-between"><span>Object Explorer</span>
            <span className="flex gap-2"><button title="Filter ⌘F" onClick={() => { setShowFilter(!showFilter); setTimeout(() => filterRef.current?.focus(), 0); }}><FilterIcon size={13} /></button><button title="Refresh" onClick={() => refreshAll()}><RefreshCw size={13} /></button></span></div>
          <div className="tbar !gap-1 !py-[1px]">
            <Menu items={[{ label: "New database…", onClick: () => setDlg({ t: "newDb" }), disabled: !canCreateDb }, { label: "New table…", onClick: () => sqlDb && setDlg({ t: "newTable", db: sqlDb, schema: cap.schemas ? (schemas[sqlDb]?.includes("public") ? "public" : schemas[sqlDb]?.[0] ?? null) : null }), disabled: !canCreateTable || !sqlDb }]} />
            <span className="text-muted">Create</span>
          </div>
          {showFilter && <div className="flex items-center gap-1 border-b border-line p-1"><input ref={filterRef} className="input" placeholder="Filter objects" value={filter} onChange={(e) => setFilter(e.target.value)} /><button className="tbtn !p-0.5" onClick={() => { setFilter(""); setShowFilter(false); }}><X size={13} /></button></div>}
          <div className="min-h-0 flex-1 overflow-auto py-1">
            <Node depth={0} label={<b className="font-normal">{conn.name} <span className="text-muted">({ver})</span></b>} open={open.has("root")} onToggle={() => toggle("root")} icon={<Server size={14} className="shrink-0 text-ok" />} />
            {open.has("root") && (
              <>
                {folder("dbs", "Databases", 1, <>
                  {loading && <div className="py-1 pl-14"><Spinner size={13} /></div>}
                  {tree.map((d) => {
                    const dk = `db:${d.name}`; const isOpen = open.has(dk);
                    return (
                      <div key={d.name}>
                        <Node depth={2} label={isKV ? `db${d.name}` : d.name} open={isOpen} selected={sqlDb === d.name && !isOpen} onToggle={() => toggle(dk, () => loadDb(d.name))} onClick={() => setSqlDb(d.name)} onDouble={() => toggle(dk, () => loadDb(d.name))}
                          icon={<Database size={14} className="shrink-0 text-[#6e6e6e]" fill="#bdbdbd" />}
                          right={<span className="text-[10.5px] text-muted">{d.detail && isKV ? d.detail : fmtBytes(d.size_bytes)}</span>}
                          menu={!conn.read_only && (cap.create_database || isKV) ? [...(isKV ? [{ label: "Flush database…", danger: true, onClick: () => setDlg({ t: "flush", db: d.name }) }] : [{ label: "New table…", onClick: () => setDlg({ t: "newTable", db: d.name, schema: null }), disabled: cap.schemas }, ...(cap.schemas ? [{ label: "New schema…", onClick: () => setDlg({ t: "newSchema", db: d.name }) }] : []), "sep" as const, { label: "Drop database…", danger: true, onClick: () => setDlg({ t: "dropDb", db: d.name }) }])] : undefined} />
                        {isOpen && (
                          <>
                            {isKV && <div className="py-0.5 pr-2" style={{ paddingLeft: 56 }}><input className="input mono" value={pattern} onChange={(e) => setPattern(e.target.value)} onKeyDown={(e) => e.key === "Enter" && loadObjects(d.name, null, true)} placeholder="key pattern, e.g. user:*" /></div>}
                            {cap.schemas ? (schemas[d.name] ?? []).map((s) => {
                              const sk = `sc:${okey(d.name, s)}`;
                              return (
                                <div key={s}>
                                  <Node depth={3} label={s} open={open.has(sk)} onToggle={() => toggle(sk, () => loadObjects(d.name, s))} onClick={() => toggle(sk, () => loadObjects(d.name, s))} icon={<Folder size={14} fill={FOLDER} color={FOLDER} className="shrink-0" />}
                                    menu={!conn.read_only ? [{ label: "New table…", onClick: () => setDlg({ t: "newTable", db: d.name, schema: s }) }, "sep", { label: "Drop schema…", danger: true, onClick: () => setDlg({ t: "dropSchema", db: d.name, schema: s }) }] : undefined} />
                                  {open.has(sk) && objList(d.name, s, 4)}
                                </div>);
                            }) : objList(d.name, null, 3)}
                          </>
                        )}
                      </div>);
                  })}
                </>, dbs.length)}
              </>
            )}
          </div>
        </aside>

        <section className="flex min-w-0 flex-1 flex-col">
          <div className="flex items-end gap-0.5 border-b border-line bg-bg px-1 pt-1">
            {docs.map((d) => (
              <div key={d.id} className={`doc-tab ${d.id === active ? "active" : ""}`} onClick={() => setActive(d.id)} title={d.sel ? `${d.sel.db}.${d.sel.name}` : d.title}>
                {d.kind === "sql" ? <FileCode2 size={13} /> : <Table2 size={13} />}<span className="truncate">{d.title}{d.kind === "sql" && sqlDb ? ` - ${sqlDb}` : ""}</span>
                <button onClick={(e) => { e.stopPropagation(); closeDoc(d.id); }} aria-label="Close tab"><X size={12} /></button>
              </div>
            ))}
          </div>
          <div className="relative min-h-0 flex-1 border-l border-line">
            {docs.map((d) => (
              <div key={d.id} className="absolute inset-0" style={{ display: d.id === active ? "block" : "none" }}>
                {d.kind === "sql"
                  ? <SqlEditor conn={conn} db={sqlDb} active={d.id === active} />
                  : <TablePanel conn={conn} target={target(d.sel!)} kind={d.sel!.kind} onChanged={() => loadObjects(d.sel!.db, d.sel!.schema, true)} />}
              </div>
            ))}
            {!docs.length && <div className="grid h-full place-items-center text-muted">No open documents. Use Query → New Query, or open a table from Object Explorer.</div>}
          </div>
        </section>
      </div>

      {dlg?.t === "newDb" && <Prompt title="New database" submit="Create" fields={[{ key: "n", label: "Name" }]} onClose={() => setDlg(null)} onSubmit={(v) => act({ op: "create_database", name: String(v.n) }, "Database created")} />}
      {dlg?.t === "newSchema" && <Prompt title="New schema" submit="Create" fields={[{ key: "n", label: "Name" }]} onClose={() => setDlg(null)} onSubmit={(v) => act({ op: "create_schema", name: String(v.n) }, "Schema created", () => loadDb(dlg.db, true))} />}
      {dlg?.t === "newTable" && <NewTable engine={conn.engine} onClose={() => setDlg(null)} onSubmit={async (name, columns) => { await api.admin(conn.id, { op: "create_table", target: { database: dlg.db, schema: dlg.schema, name }, columns }); toast("ok", `Created ${name}`); setDlg(null); await loadObjects(dlg.db, dlg.schema, true); }} />}
      {dlg?.t === "dropDb" && <Confirm title="Drop database" requireText={dlg.db} body={<>Permanently delete database <b className="mono">{dlg.db}</b> with all its data? This cannot be undone.</>} confirmLabel="Drop database" onClose={() => setDlg(null)} onConfirm={() => act({ op: "drop_database", name: dlg.db }, "Database dropped", () => setDocs((x) => x.filter((d) => d.sel?.db !== dlg.db)))} />}
      {dlg?.t === "flush" && <Confirm title="Flush database" requireText={`db${dlg.db}`} body={<>Delete <b>every key</b> in database {dlg.db}? This cannot be undone.</>} confirmLabel="Flush" onClose={() => setDlg(null)} onConfirm={() => act({ op: "flush_database", name: dlg.db }, "Database flushed")} />}
      {dlg?.t === "dropSchema" && <Confirm title="Drop schema" requireText={dlg.schema} body={<>Drop schema <b className="mono">{dlg.schema}</b>? It must be empty.</>} confirmLabel="Drop schema" onClose={() => setDlg(null)} onConfirm={() => act({ op: "drop_schema", name: dlg.schema }, "Schema dropped", () => loadDb(dlg.db, true))} />}
      {dlg?.t === "dropTable" && <Confirm title={cap.editor_language === "mongo" ? "Drop collection" : "Drop table"} requireText={dlg.o.name} body={<>Permanently delete <b className="mono">{dlg.o.name}</b> and all its data? This cannot be undone.</>} confirmLabel="Drop" onClose={() => setDlg(null)} onConfirm={() => act({ op: "drop_table", target: target(dlg.o) }, "Dropped", () => { closeDoc(`t:${dlg.o.db}.${dlg.o.schema}.${dlg.o.name}`); loadObjects(dlg.o.db, dlg.o.schema, true); })} />}
      {dlg?.t === "truncate" && <Confirm title="Truncate" requireText={dlg.o.name} body={<>Delete <b>all rows</b> from <b className="mono">{dlg.o.name}</b>? This cannot be undone.</>} confirmLabel="Truncate" onClose={() => setDlg(null)} onConfirm={() => act({ op: "truncate_table", target: target(dlg.o) }, "Truncated")} />}
      {dlg?.t === "rename" && <Prompt title={`Rename ${dlg.o.name}`} submit="Rename" fields={[{ key: "n", label: "New name", initial: dlg.o.name }]} onClose={() => setDlg(null)} onSubmit={(v) => act({ op: "rename_table", target: target(dlg.o), new_name: String(v.n) }, "Renamed", () => { closeDoc(`t:${dlg.o.db}.${dlg.o.schema}.${dlg.o.name}`); loadObjects(dlg.o.db, dlg.o.schema, true); })} />}
    </div>
  );
}
