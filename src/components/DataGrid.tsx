import { useState } from "react";
import { ArrowDown, ArrowUp } from "lucide-react";
import type { Cell } from "../types";

export const cellText = (v: Cell): string => (v === null || v === undefined ? "" : typeof v === "object" ? JSON.stringify(v) : String(v));

export default function DataGrid({ columns, rows, sort, desc, onSort, actions, onCellDouble, rowNumbers }: {
  rowNumbers?: boolean; columns: string[]; rows: Cell[][]; sort?: string | null; desc?: boolean; onSort?: (c: string) => void;
  actions?: (row: Cell[], i: number) => React.ReactNode; onCellDouble?: (row: Cell[], i: number) => void;
}) {
  const [selRow, setSelRow] = useState<number | null>(null);
  return (
    <table className="grid">
      <thead>
        <tr>
          {rowNumbers && <th className="rn" />}
          {actions && <th style={{ width: 1 }} />}
          {columns.map((c, i) => (
            <th key={c + i} onClick={() => onSort?.(c)} className={onSort ? "cursor-default hover:text-accent" : ""}>
              <span className="inline-flex items-center gap-1">{c}{sort === c && (desc ? <ArrowDown size={12} /> : <ArrowUp size={12} />)}</span>
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {rows.map((r, i) => (
          <tr key={i} className={selRow === i ? "sel" : ""} onClick={() => setSelRow(i)} onDoubleClick={() => onCellDouble?.(r, i)}>
            {rowNumbers && <td className="rn">{i + 1}</td>}
            {actions && <td style={{ width: 1, padding: "2px 6px" }}>{actions(r, i)}</td>}
            {r.map((v, j) => (
              <td key={j} title={cellText(v)} className={typeof v === "number" ? "text-right" : ""}>
                {v === null ? <span className="italic text-muted">NULL</span> : cellText(v)}
              </td>
            ))}
          </tr>
        ))}
        {!rows.length && <tr><td colSpan={columns.length + 1} className="!font-sans text-muted">No rows</td></tr>}
      </tbody>
    </table>
  );
}
