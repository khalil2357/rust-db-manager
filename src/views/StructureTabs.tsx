import { useState } from "react";
import { Pencil, Plus, Trash2, KeyRound } from "lucide-react";
import { api, errText } from "../api";
import type { AdminOp, ConnInfo, Structure, Target } from "../types";
import { Confirm, useToast } from "../components/ui";
import Prompt, { type PField } from "../components/Prompt";

type Dlg = { kind: "prompt"; title: string; fields: PField[]; submit?: string; op: (v: Record<string, string | boolean>) => AdminOp; danger?: boolean }
  | { kind: "confirm"; title: string; body: React.ReactNode; op: AdminOp; text?: string };

const split = (s: string) => s.split(",").map((x) => x.trim()).filter(Boolean);

export default function StructureTabs({ conn, target, st, tab, kind, onChanged }: { conn: ConnInfo; target: Target; st: Structure; tab: "structure" | "indexes" | "info"; kind: string; onChanged: () => void }) {
  const toast = useToast();
  const [dlg, setDlg] = useState<Dlg | null>(null);
  const sql = conn.capabilities.sql;
  const isTable = kind === "table" || kind === "collection";
  const can = !conn.read_only && isTable;
  const run = async (op: AdminOp, msg: string) => { try { await api.admin(conn.id, op); toast("ok", msg); setDlg(null); onChanged(); } catch (e) { toast("err", errText(e)); } };
  const colNames = st.columns.map((c) => c.name).join(", ");
  const hasPk = st.columns.some((c) => c.primary_key);

  return (
    <div className="min-h-0 flex-1 overflow-auto p-5">
      {tab === "structure" && (
        <div className="space-y-4">
          <div className="flex items-center gap-2"><h3 className="text-[13px] font-semibold">Columns</h3><div className="flex-1" />
            {sql && can && <>
              <button className="btn" onClick={() => setDlg({ kind: "prompt", title: "Add column", submit: "Add", fields: [{ key: "name", label: "Name" }, { key: "type", label: "Type", placeholder: "text, integer, varchar(255)…" }, { key: "nullable", label: "Nullable", type: "checkbox", initial: true }, { key: "def", label: "Default (SQL expression, optional)", placeholder: "0, 'abc', now()" }], op: (v) => ({ op: "add_column", target, name: String(v.name), data_type: String(v.type), nullable: !!v.nullable, default: String(v.def) || null }) })}><Plus size={14} />Add column</button>
              {conn.engine !== "sqlite" && (hasPk
                ? <button className="btn" onClick={() => setDlg({ kind: "confirm", title: "Drop primary key", body: <>Drop the primary key of <b>{target.name}</b>? Row editing will be disabled until a new key is added.</>, op: { op: "drop_primary_key", target } })}><KeyRound size={14} />Drop primary key</button>
                : <button className="btn" onClick={() => setDlg({ kind: "prompt", title: "Add primary key", submit: "Add", fields: [{ key: "cols", label: "Columns (comma separated)", placeholder: colNames }], op: (v) => ({ op: "add_primary_key", target, columns: split(String(v.cols)) }) })}><KeyRound size={14} />Add primary key</button>)}
            </>}</div>
          <div className="card overflow-hidden">
            <table className="grid"><thead><tr><th>Name</th><th>Type</th><th>Null</th><th>Default</th><th>Extra</th>{sql && can && <th style={{ width: 1 }} />}</tr></thead>
              <tbody>{st.columns.map((c) => (
                <tr key={c.name}><td className="!font-sans font-medium">{c.primary_key && <KeyRound size={12} className="mr-1 inline text-warn" />}{c.name}</td><td>{c.data_type}</td><td>{c.nullable ? "yes" : "no"}</td><td>{c.default ?? ""}</td><td>{c.extra ?? ""}</td>
                  {sql && can && <td style={{ padding: "2px 6px" }}><div className="flex">
                    <button className="btn btn-ghost !p-1" title="Rename" onClick={() => setDlg({ kind: "prompt", title: `Rename “${c.name}”`, submit: "Rename", fields: [{ key: "n", label: "New name", initial: c.name }], op: (v) => ({ op: "rename_column", target, name: c.name, new_name: String(v.n) }) })}><Pencil size={13} /></button>
                    <button className="btn btn-ghost !p-1 !text-danger" title="Drop" onClick={() => setDlg({ kind: "confirm", title: "Drop column", text: c.name, body: <>Drop column <b className="mono">{c.name}</b> and all its data from <b>{target.name}</b>?</>, op: { op: "drop_column", target, name: c.name } })}><Trash2 size={13} /></button></div></td>}
                </tr>))}
                {!st.columns.length && <tr><td colSpan={6} className="!font-sans text-muted">{conn.engine === "mongodb" ? "Collection is empty: fields are inferred from a sample document." : "No columns."}</td></tr>}
              </tbody></table>
          </div>
        </div>
      )}

      {tab === "indexes" && (
        <div className="space-y-8">
          <div className="space-y-3">
            <div className="flex items-center gap-2"><h3 className="text-[13px] font-semibold">Indexes</h3><div className="flex-1" />
              {can && <button className="btn" onClick={() => setDlg({ kind: "prompt", title: "Create index", submit: "Create", fields: [{ key: "name", label: "Index name", initial: `idx_${target.name}_` }, { key: "cols", label: "Columns (comma separated)", placeholder: colNames }, { key: "unique", label: "Unique", type: "checkbox" }], op: (v) => ({ op: "create_index", target, name: String(v.name), columns: split(String(v.cols)), unique: !!v.unique }) })}><Plus size={14} />Create index</button>}</div>
            <div className="card overflow-hidden"><table className="grid"><thead><tr><th>Name</th><th>Columns</th><th>Unique</th><th>Kind</th>{can && <th style={{ width: 1 }} />}</tr></thead>
              <tbody>{st.indexes.map((i) => (
                <tr key={i.name}><td className="!font-sans font-medium">{i.primary && <KeyRound size={12} className="mr-1 inline text-warn" />}{i.name}</td><td>{i.columns.join(", ")}</td><td>{i.unique ? "yes" : ""}</td><td>{i.kind ?? ""}</td>
                  {can && <td style={{ padding: "2px 6px" }}>{!i.primary && i.name !== "_id_" && <button className="btn btn-ghost !p-1 !text-danger" onClick={() => setDlg({ kind: "confirm", title: "Drop index", body: <>Drop index <b className="mono">{i.name}</b>?</>, op: { op: "drop_index", target, name: i.name } })}><Trash2 size={13} /></button>}</td>}</tr>))}
                {!st.indexes.length && <tr><td colSpan={5} className="!font-sans text-muted">No indexes.</td></tr>}</tbody></table></div>
          </div>
          {conn.capabilities.foreign_keys && (
            <div className="space-y-3">
              <div className="flex items-center gap-2"><h3 className="text-[13px] font-semibold">Foreign keys</h3><div className="flex-1" />
                {can && conn.engine !== "sqlite" && <button className="btn" onClick={() => setDlg({ kind: "prompt", title: "Add foreign key", submit: "Add", fields: [{ key: "name", label: "Constraint name", initial: `fk_${target.name}_` }, { key: "cols", label: "Columns (comma separated)" }, { key: "rt", label: "Referenced table", hint: "name, or schema.name" }, { key: "rc", label: "Referenced columns (comma separated)" }, { key: "od", label: "On delete", type: "select", options: ["NO ACTION", "CASCADE", "SET NULL", "RESTRICT"] }], op: (v) => ({ op: "add_foreign_key", target, name: String(v.name), columns: split(String(v.cols)), ref_table: String(v.rt), ref_columns: split(String(v.rc)), on_delete: String(v.od) }) })}><Plus size={14} />Add foreign key</button>}</div>
              <div className="card overflow-hidden"><table className="grid"><thead><tr><th>Name</th><th>Columns</th><th>References</th><th>On delete</th><th>On update</th>{can && <th style={{ width: 1 }} />}</tr></thead>
                <tbody>{st.foreign_keys.map((f) => (
                  <tr key={f.name}><td className="!font-sans font-medium">{f.name}</td><td>{f.columns.join(", ")}</td><td>{f.ref_schema ? `${f.ref_schema}.` : ""}{f.ref_table}({f.ref_columns.join(", ")})</td><td>{f.on_delete}</td><td>{f.on_update}</td>
                    {can && <td style={{ padding: "2px 6px" }}>{conn.engine !== "sqlite" && <button className="btn btn-ghost !p-1 !text-danger" onClick={() => setDlg({ kind: "confirm", title: "Drop foreign key", body: <>Drop foreign key <b className="mono">{f.name}</b>?</>, op: { op: "drop_foreign_key", target, name: f.name } })}><Trash2 size={13} /></button>}</td>}</tr>))}
                  {!st.foreign_keys.length && <tr><td colSpan={6} className="!font-sans text-muted">No foreign keys.</td></tr>}</tbody></table></div>
            </div>
          )}
        </div>
      )}

      {tab === "info" && (
        <div className="card max-w-xl divide-y divide-line">
          {st.info.map(([k, v]) => <div key={k} className="flex justify-between gap-6 px-4 py-2.5"><span className="text-muted">{k}</span><span className="mono select-text text-right">{v}</span></div>)}
          {!st.info.length && <div className="p-4 text-muted">No information available.</div>}
        </div>
      )}

      {dlg?.kind === "prompt" && <Prompt title={dlg.title} fields={dlg.fields} submit={dlg.submit} onClose={() => setDlg(null)} onSubmit={(v) => run(dlg.op(v), `${dlg.title}: done`)} />}
      {dlg?.kind === "confirm" && <Confirm title={dlg.title} body={dlg.body} requireText={dlg.text} confirmLabel="Confirm" onClose={() => setDlg(null)} onConfirm={() => run(dlg.op, `${dlg.title}: done`)} />}
    </div>
  );
}
