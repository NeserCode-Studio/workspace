import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { invoke } from "@tauri-apps/api/core";

export interface DesktopPreferences {
  version: number;
  start_service_with_app: boolean;
  launch_at_login: boolean;
  keep_tray: boolean;
  restore_last_route: boolean;
}

export interface ServiceStatus {
  state:
    | "stopped"
    | "starting"
    | "running"
    | "write_paused"
    | "draining"
    | "stopping";
  protocol: number;
  instance_id?: string;
  pid?: number;
  active_requests?: number;
  startup_error?: { code: string; message: string };
  settings_error?: { code: string; message: string };
}

export interface RegisteredProject {
  project_key: string;
  vault_id: string;
  project_id: string;
  vault: string;
  name: string;
  archived: boolean;
}

export function desktop<T>(op: string, fields: object = {}): Promise<T> {
  return invoke("desktop_request", { request: { op, ...fields } });
}

export function service<T>(op: string, fields: object = {}): Promise<T> {
  return desktop("service", { request: { op, ...fields } });
}

export function projectCommand<T>(
  projectKey: string,
  method: string,
  fields: object = {}
): Promise<T> {
  return service("project", {
    project_key: projectKey,
    command: { method, ...fields },
  });
}

export const getServiceStateLabels = (): Record<
  ServiceStatus["state"],
  string
> => ({
  stopped: w("已停止"),
  starting: w("正在启动"),
  running: w("运行中"),
  write_paused: w("写入已暂停"),
  stopping: w("正在停止"),
  draining: w("正在排空操作"),
});
