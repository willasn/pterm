/** 导入来源格式。 */
export type ImportFormat = "auto" | "pterm" | "ssh_config";

/** 导入结果报告（由后端 connection_import 返回）。 */
export interface ImportReport {
  format: string;
  /** 新建的连接数。 */
  imported: number;
  /** 因重复等原因跳过的条数。 */
  skipped: number;
  /** 新建连接的摘要，用于展示。 */
  connections: any[];
  /** 解析过程中的告警（如不支持的字段）。 */
  warnings: string[];
}

/** 导入导出相关默认路径（由后端 import_export_defaults 返回）。 */
export interface ImportExportDefaults {
  home_dir: string;
  ssh_config_path: string;
}

/** 完整备份导出结果（由后端 backup_export 返回）。 */
export interface BackupReport {
  path: string;
  connections: number;
  snippets: number;
  /** 是否包含加密保险库中的凭据 */
  has_secrets: boolean;
  bytes: number;
}

/** 完整备份导入结果（由后端 backup_import 返回）。 */
export interface BackupImportReport {
  path: string;
  /** 覆盖前自动保存的本机数据备份路径 */
  safety_path: string | null;
  connections: number;
  snippets: number;
  settings_restored: boolean;
  /** imported_unlocked | imported_locked | unchanged | absent */
  secrets: "imported_unlocked" | "imported_locked" | "unchanged" | "absent";
  warnings: string[];
}
