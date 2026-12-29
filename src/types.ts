export type Engine = "postgres" | "mysql" | "mariadb" | "sqlite" | "redis" | "mongodb";

export interface ConnectionConfig {
  id: string; name: string; engine: Engine; host: string; port: number; username: string;
  database: string; path: string; read_only: boolean; has_password: boolean;
}
export interface Capabilities {
  sql: boolean; schemas: boolean; transactions: boolean; foreign_keys: boolean; indexes: boolean;
  create_database: boolean; editor_language: "sql" | "redis" | "mongo";
}
export interface ConnInfo { id: string; name: string; engine: Engine; version: string; read_only: boolean; capabilities: Capabilities }
export interface Discovered { id: string; engine: Engine; host: string; port: number; name: string; version: string | null; sources: string[]; path: string | null }
export interface DbInfo { name: string; size_bytes: number | null; detail: string | null }
export interface ObjectInfo { schema: string | null; name: string; kind: string; rows_estimate: number | null }
export interface ColumnInfo { name: string; data_type: string; nullable: boolean; default: string | null; primary_key: boolean; extra: string | null }
export interface IndexInfo { name: string; columns: string[]; unique: boolean; primary: boolean; kind: string | null }
export interface ForeignKeyInfo { name: string; columns: string[]; ref_schema: string | null; ref_table: string; ref_columns: string[]; on_update: string | null; on_delete: string | null }
export interface Structure { columns: ColumnInfo[]; indexes: IndexInfo[]; foreign_keys: ForeignKeyInfo[]; info: [string, string][]; editable: boolean }
export interface Target { database?: string | null; schema?: string | null; name: string }
export interface Filter { column: string; op: string; value: string }
export interface BrowseQuery { offset: number; limit: number; sort?: string | null; desc: boolean; filters: Filter[]; search?: string | null; search_cols?: string[] }
export interface ResultColumn { name: string; type_name: string }
export type Cell = string | number | boolean | null | object;
export interface QueryResult { columns: ResultColumn[]; rows: Cell[][]; affected: number | null; duration_ms: number; truncated: boolean; total: number | null; message: string | null }
export interface HistoryEntry { id: string; connection_id: string; text: string; at_ms: number; duration_ms: number; ok: boolean; error: string | null }
export interface NewColumn { name: string; data_type: string; nullable: boolean; primary_key: boolean; default?: string | null }

export type AdminOp =
  | { op: "create_database"; name: string } | { op: "drop_database"; name: string }
  | { op: "create_schema"; name: string } | { op: "drop_schema"; name: string }
  | { op: "create_table"; target: Target; columns: NewColumn[] }
  | { op: "drop_table"; target: Target } | { op: "truncate_table"; target: Target }
  | { op: "rename_table"; target: Target; new_name: string }
  | { op: "add_column"; target: Target; name: string; data_type: string; nullable: boolean; default?: string | null }
  | { op: "drop_column"; target: Target; name: string }
  | { op: "rename_column"; target: Target; name: string; new_name: string }
  | { op: "add_primary_key"; target: Target; columns: string[] } | { op: "drop_primary_key"; target: Target }
  | { op: "add_foreign_key"; target: Target; name: string; columns: string[]; ref_table: string; ref_columns: string[]; on_delete?: string | null }
  | { op: "drop_foreign_key"; target: Target; name: string }
  | { op: "create_index"; target: Target; name: string; columns: string[]; unique: boolean }
  | { op: "drop_index"; target: Target; name: string }
  | { op: "delete_key"; target: Target } | { op: "set_ttl"; target: Target; seconds: number }
  | { op: "flush_database"; name: string };

export type Mutation =
  | { op: "insert"; values: Record<string, unknown> }
  | { op: "update"; key: Record<string, unknown>; values: Record<string, unknown> }
  | { op: "delete"; key: Record<string, unknown> };
