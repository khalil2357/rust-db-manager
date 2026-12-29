import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ArrowLeft, ChevronDown, ChevronRight, Database, Eye, FolderTree, Lock, Pencil, Search, Table2, Terminal } from "lucide-react";
import { api, errText } from "../api";
import type { ConnInfo, DbInfo, ObjectInfo, Target } from "../types";
import { Confirm, EngineIcon, ENGINES, fmtBytes, Menu, Spinner, useToast } from "../components/ui";
import Prompt from "../components/Prompt";
import NewTable from "./NewTable";
import SqlEditor from "./SqlEditor";
import TablePanel from "./TablePanel";

type Sel = { db: string; schema: string | null; name: string; kind: string };
type Dlg = { t: "newDb" } | { t: "newSchema"; db: string } | { t: "newTable"; db: string; schema: string | null }
  | { t: "dropDb"; db: string } | { t: "flush"; db: string } | { t: "dropSchema"; db: string; schema: string }
  | { t: "dropTable" | "truncate" | "rename"; o: Sel };

const okey = (db: string, schema: string | null) => `${db}\u0001${schema ?? ""}`;

export default function Workspace({ conn, onBack }: { conn: ConnInfo; onBack: () => void }) {
  const toast = useToast();
  const cap = conn.capabilities;
  const [dbs, setDbs] = useState<DbInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [open, setOpen] = useState<Set<string>>(new Set());
  const [schemas, setSchemas] = useState<Record<string, string[]>>({});
  const [objs, setObjs] = useState<Record<string, ObjectInfo[]>>({});
  const [sel, setSel] = useState<Sel | null>(null);
  const [view, setView] = useState<"table" | "sql">("sql");
  const [sqlDb, setSqlDb] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [pattern, setPattern] = useState("*");
  const [dlg, setDlg] = useState<Dlg | null>(null);
  const filterRef = useRef<HTMLInputElement>(null);
  const isKV = cap.editor_language === "redis";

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

  useEffect(() => { reloadDbs().then((d) => { const pref = d.length === 1 ? d[0] : d.find((x) => x.name !== "postgres" && x.name !== "0") ?? d[0]; if (pref) { setSqlDb(pref.name); if (d.length === 1 || conn.engine === "sqlite") { setOpen(new Set([`db:${pref.name}`])); loadDb(pref.name); } } }); }, [conn.id]); // eslint-disable-line
  useEffect(() => {
    const h = (e: KeyboardEvent) => { if ((e.metaKey || e.ctrlKey) && e.key === "f") { e.preventDefault(); filterRef.current?.focus(); } if ((e.metaKey || e.ctrlKey) && e.key === "t") { e.preventDefault(); setView("sql"); } };
    window.addEventListener("keydown", h); return () => window.removeEventListener("keydown", h);
  }, []);

  const toggle = (k: string, onOpen?: () => void) => setOpen((p) => { const n = new Set(p); if (n.has(k)) n.delete(k); else { n.add(k); onOpen?.(); } return n; });
  const refreshAll = async () => { const d = await reloadDbs(); for (const x of d) if (open.has(`db:${x.name}`)) await loadDb(x.name, true); };
  const target = (o: Sel): Target => ({ database: o.db, schema: o.schema, name: o.name });
  const act = async (op: Parameters<typeof api.admin>[1], msg: string, after?: () => void) => { try { await api.admin(conn.id, op); toast("ok", msg); setDlg(null); after?.(); await refreshAll(); } catch (e) { toast("err", errText(e)); } };
  const match = (n: string) => !filter || n.toLowerCase().includes(filter.toLowerCase());

  const objRow = (db: string, schema: string | null, o: ObjectInfo) => {
    const s: Sel = { db, schema, name: o.name, kind: o.kind };
    const active = sel?.db === db && sel.schema === schema && sel.name === o.name && view === "table";
    return (
      <div key={`${db}${schema}${o.name}`} className={`group flex items-center gap-1.5 rounded-md py-1 pl-1 pr-1 ${active ? "bg-accent/15 text-accent" : "hover:bg-panel2"}`} onClick={() => { setSel(s); setView("table"); setSqlDb(db); }}>
        {isKV ? <span className="chip !px-1.5 !py-0 !text-[10px]">{o.kind}</span> : o.kind.includes("view") ? <Eye size={13} className="shrink-0 opacity-70" /> : <Table2 size={13} className="shrink-0 opacity-70" />}
        <span className="min-w-0 flex-1 truncate" title={o.name}>{o.name}</span>
        {o.rows_estimate != null && !isKV && <span className="text-[10.5px] text-muted">{o.rows_estimate > 0 ? o.rows_estimate.toLocaleString() : ""}</span>}
        {!conn.read_only && !isKV && <div className="opacity-0 group-hover:opacity-100"><Menu items={[{ label: "Rename…", onClick: () => setDlg({ t: "rename", o: s }) }, { label: "Truncate…", onClick: () => setDlg({ t: "truncate", o: s }), disabled: o.kind.includes("view") }, "sep", { label: "Drop…", danger: true, onClick: () => setDlg({ t: "dropTable", o: s }) }]} /></div>}
      </div>
    );
  };

  const objList = (db: string, schema: string | null, pad: string) => {
    const list = (objs[okey(db, schema)] ?? []).filter((o) => match(o.name));
    return <div className={pad}>{objs[okey(db, schema)] ? list.map((o) => objRow(db, schema, o)) : <div className="p-2"><Spinner size={14} /></div>}
      {objs[okey(db, schema)] && !list.length && <div className="px-2 py-1 text-[12px] text-muted">{isKV ? "No keys" : cap.editor_language === "mongo" ? "No collections" : "No tables"}</div>}</div>;
  };

  const tree = useMemo(() => dbs.filter((d) => !filter || d.name.toLowerCase().includes(filter.toLowerCase()) || open.has(`db:${d.name}`)), [dbs, filter, open]);
  const canCreateDb = cap.create_database && !conn.read_only;
  const canCreateTable = !conn.read_only && !isKV;

  return (
    <div className="flex h-full">
      <aside className="flex w-[290px] shrink-0 flex-col border-r border-line bg-panel/60">
        <div data-tauri-drag-region className="flex items-center gap-2 px-3 pb-2 pt-3 pl-[84px]">
          <button className="btn btn-ghost !p-1" onClick={onBack} title="Connections"><ArrowLeft size={16} /></button>
        </div>
        <div className="flex items-center gap-2.5 px-4 pb-3">
          <EngineIcon engine={conn.engine} size={34} />
          <div className="min-w-0 flex-1"><div className="truncate font-semibold">{conn.name}</div><div className="truncate text-[11px] text-muted">{ENGINES[conn.engine].label} {conn.version.split(/[\s(]/)[0]}</div></div>
          <span className={`chip ${conn.read_only ? "!text-warn" : ""}`} title={conn.read_only ? "Writes are blocked" : "Writes are allowed"}>{conn.read_only ? <Lock size={10} /> : <Pencil size={10} />}{conn.read_only ? "RO" : "RW"}</span>
        </div>
        <div className="flex items-center gap-1.5 px-3 pb-2">
          <div className="relative flex-1"><Search size={13} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-muted" /><input ref={filterRef} className="input !pl-7" placeholder="Filter  ⌘F" value={filter} onChange={(e) => setFilter(e.target.value)} /></div>
          <Menu items={[
            { label: "New database…", onClick: () => setDlg({ t: "newDb" }), disabled: !canCreateDb },
            { label: "New table…", onClick: () => sqlDb && setDlg({ t: "newTable", db: sqlDb, schema: cap.schemas ? (schemas[sqlDb]?.includes("public") ? "public" : schemas[sqlDb]?.[0] ?? null) : null }), disabled: !canCreateTable || !sqlDb },
            { label: "Refresh all", onClick: () => refreshAll() }]} />
        </div>
        <div className="min-h-0 flex-1 overflow-auto px-2 pb-3">
          {loading && <div className="p-3"><Spinner /></div>}
          {tree.map((d) => {
            const dk = `db:${d.name}`; const isOpen = open.has(dk);
            return (
              <div key={d.name}>
                <div className="group flex items-center gap-1 rounded-md py-1 pr-1 hover:bg-panel2" onClick={() => { setSqlDb(d.name); toggle(dk, () => loadDb(d.name)); }}>
                  {isOpen ? <ChevronDown size={14} className="text-muted" /> : <ChevronRight size={14} className="text-muted" />}
                  <Database size={14} className="shrink-0 text-accent" />
                  <span className="min-w-0 flex-1 truncate font-medium">{isKV ? `db${d.name}` : d.name}</span>
                  <span className="text-[10.5px] text-muted">{d.detail && isKV ? d.detail : fmtBytes(d.size_bytes)}</span>
                  {!conn.read_only && (cap.create_database || isKV) && <div className="opacity-0 group-hover:opacity-100"><Menu items={[...(isKV ? [{ label: "Flush database…", danger: true, onClick: () => setDlg({ t: "flush", db: d.name }) }] : [{ label: "New table…", onClick: () => setDlg({ t: "newTable", db: d.name, schema: null }), disabled: cap.schemas }, ...(cap.schemas ? [{ label: "New schema…", onClick: () => setDlg({ t: "newSchema", db: d.name }) }] : []), "sep" as const, { label: "Drop database…", danger: true, onClick: () => setDlg({ t: "dropDb", db: d.name }) }])]} /></div>}
                </div>
                {isOpen && (
                  <div className="ml-3 border-l border-line pl-1">
                    {isKV && <div className="flex gap-1 p-1"><input className="input mono !py-0.5" value={pattern} onChange={(e) => setPattern(e.target.value)} onKeyDown={(e) => e.key === "Enter" && loadObjects(d.name, null, true)} placeholder="key pattern, e.g. user:*" /></div>}
                    {cap.schemas ? (schemas[d.name] ?? []).map((s) => {
                      const sk = `sc:${okey(d.name, s)}`; const so = open.has(sk);
                      return (
                        <div key={s}>
                          <div className="group flex items-center gap-1 rounded-md py-1 hover:bg-panel2" onClick={() => toggle(sk, () => loadObjects(d.name, s))}>
                            {so ? <ChevronDown size={13} className="text-muted" /> : <ChevronRight size={13} className="text-muted" />}<FolderTree size={13} className="text-muted" /><span className="flex-1 truncate">{s}</span>
                            {!conn.read_only && <div className="opacity-0 group-hover:opacity-100"><Menu items={[{ label: "New table…", onClick: () => setDlg({ t: "newTable", db: d.name, schema: s }) }, "sep", { label: "Drop schema…", danger: true, onClick: () => setDlg({ t: "dropSchema", db: d.name, schema: s }) }]} /></div>}
                          </div>
                          {so && objList(d.name, s, "ml-3")}
                        </div>);
                    }) : objList(d.name, null, "")}
                  </div>
                )}
              </div>);
          })}
        </div>
        <button className={`m-3 mt-0 btn justify-center ${view === "sql" ? "btn-primary" : ""}`} onClick={() => setView("sql")}><Terminal size={14} />{cap.editor_language === "sql" ? "SQL editor" : cap.editor_language === "redis" ? "Command console" : "Command runner"}</button>
      </aside>

      <section className="min-w-0 flex-1 bg-bg">
        <div data-tauri-drag-region className="h-[38px] border-b border-line" />
        <div className="h-[calc(100%-38px)]">
          {view === "sql" || !sel
            ? <SqlEditor key={`${conn.id}${sqlDb}`} conn={conn} db={sqlDb} />
            : <TablePanel conn={conn} target={target(sel)} kind={sel.kind} onChanged={() => loadObjects(sel.db, sel.schema, true)} />}
        </div>
      </section>

      {dlg?.t === "newDb" && <Prompt title="New database" submit="Create" fields={[{ key: "n", label: "Name" }]} onClose={() => setDlg(null)} onSubmit={(v) => act({ op: "create_database", name: String(v.n) }, "Database created")} />}
      {dlg?.t === "newSchema" && <Prompt title="New schema" submit="Create" fields={[{ key: "n", label: "Name" }]} onClose={() => setDlg(null)} onSubmit={(v) => act({ op: "create_schema", name: String(v.n) }, "Schema created", () => loadDb(dlg.db, true))} />}
      {dlg?.t === "newTable" && <NewTable engine={conn.engine} onClose={() => setDlg(null)} onSubmit={async (name, columns) => { await api.admin(conn.id, { op: "create_table", target: { database: dlg.db, schema: dlg.schema, name }, columns }); toast("ok", `Created ${name}`); setDlg(null); await loadObjects(dlg.db, dlg.schema, true); }} />}
      {dlg?.t === "dropDb" && <Confirm title="Drop database" requireText={dlg.db} body={<>Permanently delete database <b className="mono">{dlg.db}</b> with all its data? This cannot be undone.</>} confirmLabel="Drop database" onClose={() => setDlg(null)} onConfirm={() => act({ op: "drop_database", name: dlg.db }, "Database dropped", () => { if (sel?.db === dlg.db) setSel(null); })} />}
      {dlg?.t === "flush" && <Confirm title="Flush database" requireText={`db${dlg.db}`} body={<>Delete <b>every key</b> in database {dlg.db}? This cannot be undone.</>} confirmLabel="Flush" onClose={() => setDlg(null)} onConfirm={() => act({ op: "flush_database", name: dlg.db }, "Database flushed")} />}
      {dlg?.t === "dropSchema" && <Confirm title="Drop schema" requireText={dlg.schema} body={<>Drop schema <b className="mono">{dlg.schema}</b>? It must be empty.</>} confirmLabel="Drop schema" onClose={() => setDlg(null)} onConfirm={() => act({ op: "drop_schema", name: dlg.schema }, "Schema dropped", () => loadDb(dlg.db, true))} />}
      {dlg?.t === "dropTable" && <Confirm title={cap.editor_language === "mongo" ? "Drop collection" : "Drop table"} requireText={dlg.o.name} body={<>Permanently delete <b className="mono">{dlg.o.name}</b> and all its data? This cannot be undone.</>} confirmLabel="Drop" onClose={() => setDlg(null)} onConfirm={() => act({ op: "drop_table", target: target(dlg.o) }, "Dropped", () => { if (sel?.name === dlg.o.name) setSel(null); loadObjects(dlg.o.db, dlg.o.schema, true); })} />}
      {dlg?.t === "truncate" && <Confirm title="Truncate" requireText={dlg.o.name} body={<>Delete <b>all rows</b> from <b className="mono">{dlg.o.name}</b>? This cannot be undone.</>} confirmLabel="Truncate" onClose={() => setDlg(null)} onConfirm={() => act({ op: "truncate_table", target: target(dlg.o) }, "Truncated")} />}
      {dlg?.t === "rename" && <Prompt title={`Rename ${dlg.o.name}`} submit="Rename" fields={[{ key: "n", label: "New name", initial: dlg.o.name }]} onClose={() => setDlg(null)} onSubmit={(v) => act({ op: "rename_table", target: target(dlg.o), new_name: String(v.n) }, "Renamed", () => { setSel(null); loadObjects(dlg.o.db, dlg.o.schema, true); })} />}
    </div>
  );
}
