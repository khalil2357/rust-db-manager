import { useState } from "react";
import { Plus, X } from "lucide-react";
import type { Engine, NewColumn } from "../types";
import { Field, Modal, Spinner } from "../components/ui";

const IDT: Partial<Record<Engine, string>> = { postgres: "bigserial", mysql: "bigint auto_increment", mariadb: "bigint auto_increment", sqlite: "integer" };
const TXT: Partial<Record<Engine, string>> = { postgres: "text", mysql: "varchar(255)", mariadb: "varchar(255)", sqlite: "text" };

export default function NewTable({ engine, onSubmit, onClose }: { engine: Engine; onSubmit: (name: string, cols: NewColumn[]) => Promise<void>; onClose: () => void }) {
  const doc = engine === "mongodb";
  const [name, setName] = useState("");
  const [cols, setCols] = useState<NewColumn[]>([{ name: "id", data_type: IDT[engine] ?? "integer", nullable: false, primary_key: true }, { name: "name", data_type: TXT[engine] ?? "text", nullable: true, primary_key: false }]);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const upd = (i: number, p: Partial<NewColumn>) => setCols(cols.map((c, j) => (j === i ? { ...c, ...p } : c)));
  return (
    <Modal title={doc ? "New collection" : "New table"} onClose={onClose} width={620}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn btn-primary" disabled={busy || !name.trim()} onClick={async () => { setBusy(true); setErr(""); try { await onSubmit(name.trim(), cols.filter((c) => c.name.trim())); } catch (e) { setErr(e instanceof Error ? e.message : String(e)); } finally { setBusy(false); } }}>{busy && <Spinner />}Create</button></>}>
      <div className="space-y-4">
        <Field label="Name"><input className="input" value={name} onChange={(e) => setName(e.target.value)} autoFocus /></Field>
        {!doc && <div className="space-y-2">
          <div className="grid grid-cols-[1fr_1fr_44px_44px_24px] gap-2 text-[11px] font-medium text-muted"><span>Column</span><span>Type</span><span>Null</span><span>PK</span><span /></div>
          {cols.map((c, i) => (
            <div key={i} className="grid grid-cols-[1fr_1fr_44px_44px_24px] items-center gap-2">
              <input className="input" value={c.name} onChange={(e) => upd(i, { name: e.target.value })} />
              <input className="input mono" value={c.data_type} onChange={(e) => upd(i, { data_type: e.target.value })} />
              <input type="checkbox" checked={c.nullable} onChange={(e) => upd(i, { nullable: e.target.checked })} />
              <input type="checkbox" checked={c.primary_key} onChange={(e) => upd(i, { primary_key: e.target.checked })} />
              <button className="btn btn-ghost !p-0.5" onClick={() => setCols(cols.filter((_, j) => j !== i))}><X size={14} /></button>
            </div>))}
          <button className="btn" onClick={() => setCols([...cols, { name: "", data_type: TXT[engine] ?? "text", nullable: true, primary_key: false }])}><Plus size={13} />Column</button>
        </div>}
        {err && <div className="select-text whitespace-pre-wrap rounded-lg bg-danger/10 p-2.5 text-danger">{err}</div>}
      </div>
    </Modal>
  );
}
