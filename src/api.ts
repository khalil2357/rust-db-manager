import { invoke } from "@tauri-apps/api/core";
import type * as T from "./types";

export class AppError extends Error {
  kind: string;
  constructor(kind: string, message: string) { super(message); this.kind = kind; }
}
async function call<R>(cmd: string, args?: Record<string, unknown>): Promise<R> {
  try { return await invoke<R>(cmd, args); }
  catch (e: unknown) {
    const o = e as { kind?: string; message?: string };
    throw new AppError(o?.kind ?? "unknown", o?.message ?? String(e));
  }
}
export const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

export type ConnInput = T.ConnectionConfig & { password?: string | null };

export const api = {
  connections: () => call<T.ConnectionConfig[]>("list_connections"),
  save: (input: ConnInput) => call<T.ConnectionConfig>("save_connection", { input }),
  remove: (id: string) => call<void>("delete_connection", { id }),
  test: (input: ConnInput) => call<{ version: string; ms: number }>("test_connection", { input }),
  connect: (id: string) => call<T.ConnInfo>("connect", { id }),
  disconnect: (id: string) => call<void>("disconnect", { id }),
  active: () => call<T.ConnInfo[]>("active_connections"),
  discover: (includeFiles: boolean) => call<T.Discovered[]>("discover", { includeFiles }),
  databases: (id: string) => call<T.DbInfo[]>("list_databases", { id }),
  schemas: (id: string, db: string) => call<string[]>("list_schemas", { id, db }),
  objects: (id: string, db: string, schema?: string | null, force = false) => call<T.ObjectInfo[]>("list_objects", { id, db, schema: schema ?? null, force }),
  structure: (id: string, target: T.Target) => call<T.Structure>("structure", { id, target }),
  browse: (id: string, target: T.Target, query: T.BrowseQuery) => call<T.QueryResult>("browse", { id, target, query }),
  mutate: (id: string, target: T.Target, mutation: T.Mutation) => call<number>("mutate", { id, target, mutation }),
  execute: (id: string, db: string | null, text: string, params: (string | null)[], maxRows = 1000) => call<T.QueryResult>("execute", { id, db, text, params, maxRows }),
  admin: (id: string, op: T.AdminOp) => call<void>("admin", { id, op }),
  history: (id: string) => call<T.HistoryEntry[]>("history", { id }),
  clearHistory: (id: string) => call<void>("clear_history", { id }),
};
