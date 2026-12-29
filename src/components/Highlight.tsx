import type { ReactNode } from "react";

const SQL_KW = new Set(("select from where and or not in is null like ilike between join left right inner outer full cross on as group by order having limit offset insert into values update set delete create alter drop truncate table view index unique primary key foreign references default constraint add column rename to distinct union all case when then else end exists with returning begin commit rollback explain analyze using asc desc if cascade restrict true false pragma show describe use database schema").split(" "));
const RE_SQL = /(--[^\n]*|\/\*[\s\S]*?\*\/)|('(?:[^']|'')*'?)|("(?:[^"]|"")*"?|`[^`]*`?)|(\b\d+(?:\.\d+)?\b)|([A-Za-z_][A-Za-z0-9_]*)(\s*\()?/g;
const RE_JSON = /("(?:[^"\\]|\\.)*"?)(\s*:)?|(-?\b\d+(?:\.\d+)?(?:[eE][+-]?\d+)?\b)|\b(true|false|null)\b/g;

export function highlight(text: string, lang: "sql" | "redis" | "mongo"): ReactNode[] {
  const out: ReactNode[] = [];
  let last = 0, k = 0;
  const push = (s: string, cls?: string) => { if (s) out.push(cls ? <span key={k++} className={cls}>{s}</span> : s); };
  if (lang === "redis") {
    text.split("\n").forEach((line, i, arr) => {
      const m = /^(\s*)(\S+)(.*)$/s.exec(line);
      if (m) { push(m[1]); push(m[2], "tok-k"); String(m[3]).split(/("(?:[^"\\]|\\.)*"?|'[^']*'?)/).forEach((p, j) => push(p, j % 2 ? "tok-s" : /^\s*\d+\s*$/.test(p) ? "tok-n" : undefined)); } else push(line);
      if (i < arr.length - 1) push("\n");
    });
    return out;
  }
  const re = new RegExp((lang === "mongo" ? RE_JSON : RE_SQL).source, "g");
  let m: RegExpExecArray | null;
  while ((m = re.exec(text))) {
    push(text.slice(last, m.index)); last = m.index + m[0].length;
    if (lang === "mongo") {
      if (m[1]) { push(m[1], m[2] ? "tok-f" : "tok-s"); push(m[2] ?? ""); } else if (m[3]) push(m[3], "tok-n"); else push(m[4], "tok-k");
    } else if (m[1]) push(m[1], "tok-c");
    else if (m[2]) push(m[2], "tok-s");
    else if (m[3]) push(m[3], "tok-f");
    else if (m[4]) push(m[4], "tok-n");
    else if (m[5]) { if (SQL_KW.has(m[5].toLowerCase())) { push(m[5], "tok-k"); push(m[6] ?? ""); } else if (m[6]) { push(m[5], "tok-f"); push(m[6]); } else push(m[5]); }
  }
  push(text.slice(last));
  return out;
}
