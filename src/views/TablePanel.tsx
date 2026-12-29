import { useCallback, useEffect, useMemo, useState } from "react";
import { Search, ChevronLeft, ChevronRight, Filter, Pencil, Plus, RefreshCw, Trash2, X, Lock, Clock } from "lucide-react";
import { api, errText } from "../api";
import type { BrowseQuery, Cell, ConnInfo, Filter as F, QueryResult, Structure, Target } from "../types";
import { Confirm, Spinner, useToast } from "../components/ui";
import DataGrid from "../components/DataGrid";
import Prompt from "../components/Prompt";
import RowEditor from "./RowEditor";
import StructureTabs from "./StructureTabs";

const OPS = [["eq", "="], ["ne", "≠"], ["contains", "contains"], ["starts", "starts with"], ["gt", ">"], ["gte", "≥"], ["lt", "<"], ["lte", "≤"], ["null", "is null"], ["notnull", "not null"]];

export default function TablePanel({ conn, target, kind, onChanged }: { conn: ConnInfo; target: Target; kind: string; onChanged: () => void }) {
  const toast = useToast();
  const [tab, setTab] = useState<"records" | "structure" | "indexes" | "info">("records");
  const [st, setSt] = useState<Structure | null>(null);
  const [res, setRes] = useState<QueryResult | null>(null);
  const [q, setQ] = useState<BrowseQuery>({ offset: 0, limit: 100, desc: false, filters: [] });
  const [sq, setSq] = useState("");
  const [draft, setDraft] = useState<F[]>([]);
  const [showFilters, setShowFilters] = useState(false);
  const [loading, setLoading] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [edit, setEdit] = useState<{ mode: "insert" | "edit"; row?: Cell[] } | null>(null);
  const [del, setDel] = useState<Cell[] | null>(null);
  const [ttl, setTtl] = useState(false);
  const [delKey, setDelKey] = useState(false);
  const key = `${conn.id}|${target.database}|${target.schema}|${target.name}`;
  const ro = conn.read_only;
  const isKV = conn.capabilities.editor_language === "redis";
  const isDoc = conn.capabilities.editor_language === "mongo";
  const canFilter = !isKV;

  const loadStructure = useCallback(async () => { try { setSt(await api.structure(conn.id, target)); } catch (e) { setErr(errText(e)); } }, [conn.id, target]); // eslint-disable-line
  const load = useCallback(async (query: BrowseQuery) => {
    setLoading(true); setErr(null);
    try { setRes(await api.browse(conn.id, target, query)); } catch (e) { setErr(errText(e)); setRes(null); } finally { setLoading(false); }
  }, [conn.id, target]); // eslint-disable-line

  useEffect(() => { setTab("records"); setSt(null); setRes(null); setDraft([]); setSq(""); const nq = { offset: 0, limit: 100, desc: false, filters: [] }; setQ(nq); loadStructure(); load(nq); }, [key]); // eslint-disable-line
  const apply = (nq: BrowseQuery) => { setQ(nq); load(nq); };
  const refresh = () => { loadStructure(); load(q); };
  const names = useMemo(() => res?.columns.map((c) => c.name) ?? [], [res]);
  const pk = useMemo(() => (st?.columns ?? []).filter((c) => c.primary_key).map((c) => c.name), [st]);
  const keyOf = (row: Cell[]) => Object.fromEntries(pk.map((n) => [n, row[names.indexOf(n)]]));
  const editable = !!st?.editable && !ro && kind !== "view" && kind !== "matview";
  const total = res?.total ?? 0;
  const page = Math.floor(q.offset / q.limit) + 1;

  const tabs: [typeof tab, string][] = isKV ? [["records", "Value"], ["structure", "Info"]] : [["records", "Records"], ["structure", "Structure"], ["indexes", conn.capabilities.indexes ? "Indexes & keys" : ""], ["info", "Info"]];

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-3 border-b border-line px-4 py-2">
        <div className="min-w-0"><div className="truncate text-[15px] font-semibold">{target.name}</div>
          <div className="mono truncate text-[11px] text-muted">{[target.database, target.schema].filter(Boolean).join(".")} · {kind}</div></div>
        <div className="ml-4 flex gap-1 rounded-lg bg-panel2 p-0.5">
          {tabs.filter((t) => t[1]).map(([k, l]) => <button key={k} onClick={() => setTab(k)} className={`rounded-md px-3 py-1 ${tab === k ? "bg-panel font-medium shadow-sm" : "text-muted"}`}>{l}</button>)}
        </div>
        <div className="flex-1" />
        {ro && <span className="chip !text-warn"><Lock size={10} />read-only</span>}
        <button className="btn btn-ghost !p-1.5" onClick={refresh} title="Refresh"><RefreshCw size={14} /></button>
      </div>

      {tab === "records" && (
        <>
          <div className="flex items-center gap-2 border-b border-line px-4 py-2">
            {canFilter && <button className={`btn ${q.filters.length ? "!border-accent !text-accent" : ""}`} onClick={() => { setShowFilters(!showFilters); if (!draft.length) setDraft([{ column: names[0] ?? "", op: "contains", value: "" }]); }}><Filter size={14} />Filter{q.filters.length ? ` (${q.filters.length})` : ""}</button>}
            {canFilter && (
              <div className="relative">
                <Search size={13} className="pointer-events-none absolute left-2 top-1/2 -translate-y-1/2 text-muted" />
                <input spellCheck={false} autoCorrect="off" autoCapitalize="off" className="input !pl-7 w-56" placeholder="Search all columns…" value={sq} onChange={(e) => setSq(e.target.value)}
                  onKeyDown={(e) => { if (e.key === "Enter") apply({ ...q, offset: 0, search: sq.trim() || null, search_cols: names }); if (e.key === "Escape") { setSq(""); apply({ ...q, offset: 0, search: null }); } }} />
              </div>
            )}
            {editable && (isKV ? <button className="btn" onClick={() => setEdit({ mode: "insert" })}><Plus size={14} />Add</button> : <button className="btn" onClick={() => setEdit({ mode: "insert" })}><Plus size={14} />Insert row</button>)}
            {isKV && !ro && <><button className="btn" onClick={() => setTtl(true)}><Clock size={14} />TTL</button><button className="btn btn-ghost !text-danger" onClick={() => setDelKey(true)}><Trash2 size={14} />Delete key</button></>}
            {!editable && !ro && st && !isKV && <span className="chip" title="Editing needs a primary key on a base table">read-only table (no primary key / view)</span>}
            <div className="flex-1" />
            {loading && <Spinner />}
            {res && <span className="text-muted">{res.duration_ms} ms</span>}
          </div>
          {showFilters && canFilter && (
            <div className="space-y-1.5 border-b border-line bg-panel px-4 py-2.5">
              {draft.map((f, i) => (
                <div key={i} className="flex items-center gap-2">
                  <select className="input !w-44" value={f.column} onChange={(e) => setDraft(draft.map((x, j) => (j === i ? { ...x, column: e.target.value } : x)))}>{names.map((n) => <option key={n}>{n}</option>)}</select>
                  <select className="input !w-32" value={f.op} onChange={(e) => setDraft(draft.map((x, j) => (j === i ? { ...x, op: e.target.value } : x)))}>{OPS.map(([v, l]) => <option key={v} value={v}>{l}</option>)}</select>
                  {f.op !== "null" && f.op !== "notnull" && <input className="input flex-1" value={f.value} placeholder="value" onChange={(e) => setDraft(draft.map((x, j) => (j === i ? { ...x, value: e.target.value } : x)))} onKeyDown={(e) => e.key === "Enter" && apply({ ...q, offset: 0, filters: draft })} />}
                  <button className="btn btn-ghost !p-1" onClick={() => setDraft(draft.filter((_, j) => j !== i))}><X size={14} /></button>
                </div>
              ))}
              <div className="flex gap-2"><button className="btn" onClick={() => setDraft([...draft, { column: names[0] ?? "", op: "contains", value: "" }])}><Plus size={13} />Condition</button>
                <button className="btn btn-primary" onClick={() => apply({ ...q, offset: 0, filters: draft })}>Apply</button>
                <button className="btn" onClick={() => { setDraft([]); apply({ ...q, offset: 0, filters: [] }); }}>Clear</button></div>
            </div>
          )}
          <div className="min-h-0 flex-1 overflow-auto">
            {err && <div className="m-4 select-text whitespace-pre-wrap rounded-lg bg-danger/10 p-3 text-danger">{err}</div>}
            {res && <DataGrid columns={names} rows={res.rows} sort={q.sort} desc={q.desc} onSort={isKV ? undefined : (c) => apply({ ...q, offset: 0, sort: c, desc: q.sort === c ? !q.desc : false })}
              onCellDouble={editable ? (r) => setEdit({ mode: "edit", row: r }) : undefined}
              actions={editable ? (r) => (<div className="flex gap-0.5 opacity-60 hover:opacity-100">
                <button className="btn btn-ghost !p-1" title="Edit" onClick={() => setEdit({ mode: "edit", row: r })}><Pencil size={13} /></button>
                {!(isKV && st?.info.find((i) => i[0] === "Type")?.[1] === "string") && <button className="btn btn-ghost !p-1 !text-danger" title="Delete" onClick={() => setDel(r)}><Trash2 size={13} /></button>}</div>) : undefined} />}
          </div>
          <div className="flex items-center gap-3 border-t border-line px-4 py-2 text-muted">
            <span>{total ? `${q.offset + 1}–${Math.min(q.offset + q.limit, total)} of ${total.toLocaleString()}` : "0 rows"}</span>
            <div className="flex-1" />
            <select className="input !w-24" value={q.limit} onChange={(e) => apply({ ...q, offset: 0, limit: Number(e.target.value) })}>{[50, 100, 500, 1000].map((n) => <option key={n} value={n}>{n} / page</option>)}</select>
            <button className="btn !p-1.5" disabled={q.offset === 0} onClick={() => apply({ ...q, offset: Math.max(0, q.offset - q.limit) })}><ChevronLeft size={14} /></button>
            <span>Page {page}</span>
            <button className="btn !p-1.5" disabled={q.offset + q.limit >= total} onClick={() => apply({ ...q, offset: q.offset + q.limit })}><ChevronRight size={14} /></button>
          </div>
        </>
      )}

      {tab !== "records" && st && <StructureTabs conn={conn} target={target} st={st} tab={isKV ? "info" : tab} kind={kind} onChanged={() => { refresh(); onChanged(); }} />}

      {edit && st && res && (
        <RowEditor mode={edit.mode} columns={st.columns} names={names} row={edit.row} document={isDoc}
          onClose={() => setEdit(null)}
          onSubmit={async (values) => {
            if (edit.mode === "insert") {
              await api.mutate(conn.id, target, { op: "insert", values: isKV ? { ...values } : values });
            } else {
              const key = isKV && !pk.length ? {} : keyOf(edit.row!);
              if (!Object.keys(values).length) { setEdit(null); return; }
              await api.mutate(conn.id, target, { op: "update", key, values });
            }
            toast("ok", edit.mode === "insert" ? "Row inserted" : "Row updated"); setEdit(null); refresh();
          }} />
      )}
      {del && <Confirm title="Delete row" body={<>Delete this row{pk.length ? <> (<span className="mono">{pk.map((n) => `${n}=${cellStr(del[names.indexOf(n)])}`).join(", ")}</span>)</> : ""}? This cannot be undone.</>}
        onClose={() => setDel(null)} onConfirm={async () => { try { await api.mutate(conn.id, target, { op: "delete", key: keyOf(del) }); toast("ok", "Row deleted"); setDel(null); refresh(); } catch (e) { toast("err", errText(e)); } }} />}
      {ttl && <Prompt title="Set TTL" submit="Set" onClose={() => setTtl(false)} fields={[{ key: "s", label: "Seconds (negative = persist forever)", initial: "3600" }]}
        onSubmit={async (v) => { try { await api.admin(conn.id, { op: "set_ttl", target, seconds: Number(v.s) }); toast("ok", "TTL updated"); setTtl(false); refresh(); } catch (e) { toast("err", errText(e)); } }} />}
      {delKey && <Confirm title="Delete key" requireText={target.name} body={<>Delete key <b className="mono">{target.name}</b>?</>} onClose={() => setDelKey(false)}
        onConfirm={async () => { try { await api.admin(conn.id, { op: "delete_key", target }); toast("ok", "Key deleted"); setDelKey(false); onChanged(); } catch (e) { toast("err", errText(e)); } }} />}
      {!st && !err && <div className="p-6"><Spinner /></div>}
    </div>
  );
}
const cellStr = (c: Cell | undefined) => (c === null || c === undefined ? "NULL" : typeof c === "object" ? JSON.stringify(c) : String(c));
