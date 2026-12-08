import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useEffect, useState, useRef, useLayoutEffect } from "react";
import { toast } from "sonner";
import { Hint } from "./workspace/feedback";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Activity,
  FolderKanban,
  LogOut,
  Pause,
  Play,
  RefreshCw,
  Settings,
  Square,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Separator } from "@/components/ui/separator";
import { WindowUtils } from "@/lib/window.utils";
import { desktop, service, getServiceStateLabels } from "@/lib/desktop-api";
import { errorText } from "@/lib/plan-api";
import { useServiceStatus } from "./workspace/useServiceStatus";

export default function TrayMenu() {
  const w = useWorkspaceI18n();
  const { status, refresh } = useServiceStatus();
  const [busy, setBusy] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const node = root.current;
    if (!node) return;
    let lastHeight = 0;
    const resize = () => {
      const height = Math.ceil(node.getBoundingClientRect().height);
      if (height === lastHeight || height <= 0) return;
      lastHeight = height;
      void desktop("tray_layout", { height }).catch(() => {
        lastHeight = 0;
      });
    };
    resize();
    const observer = new ResizeObserver(resize);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);
  useEffect(() => {
    const win = getCurrentWindow();
    const subscription = win.onFocusChanged(({ payload }) => {
      if (!payload) void win.hide();
      else void refresh();
    });
    return () => {
      void subscription.then((unlisten) => unlisten());
    };
  }, [refresh]);
  async function open(path: string) {
    const main = await WindowUtils.getWindowByLabel("main");
    if (main) await main.emit("navigate", path);
    await WindowUtils.showAndFocus("main");
    await getCurrentWindow().hide();
  }
  async function control(action: string) {
    if (busy) return;
    setBusy(true);
    try {
      if (action === "pause")
        await service("pause", { paused: status?.state !== "write_paused" });
      else await desktop("control", { action });
      await refresh();
    } catch (error) {
      toast.error(errorText(error));
    } finally {
      setBusy(false);
    }
  }
  const running = !!status && status.state !== "stopped";
  return (
    <div ref={root} className="bg-popover text-popover-foreground border p-2">
      <div className="flex items-center justify-between px-2 py-2 text-sm">
        <span className="font-medium">Workspace</span>
        <Hint>{w("退出桌面后 Agent 服务继续运行。")}</Hint>
        <span className="text-muted-foreground text-xs">
          {status ? getServiceStateLabels()[status.state] : w("连接中")}
        </span>
      </div>
      <Separator />
      <div className="grid gap-0.5 py-1 [&>button]:h-8 [&>button]:justify-start [&>button]:text-sm">
        <Button variant="ghost" onClick={() => void open("/projects")}>
          <FolderKanban />
          {w("项目中心")}
        </Button>
        <Button
          variant="ghost"
          disabled={busy || running || !status}
          onClick={() => void control("start")}
        >
          <Play />
          {w("启动服务")}
        </Button>
        <Button
          variant="ghost"
          disabled={busy || !running}
          onClick={() => void control("stop")}
        >
          <Square />
          {w("停止服务")}
        </Button>
        <Button
          variant="ghost"
          disabled={busy || !running}
          onClick={() => void control("restart")}
        >
          <RefreshCw />
          {w("重启服务")}
        </Button>
        <Button
          variant="ghost"
          disabled={busy || !running}
          onClick={() => void control("pause")}
        >
          <Pause />
          {status?.state === "write_paused" ? w("恢复写入") : w("暂停写入")}
        </Button>
        <Button variant="ghost" onClick={() => void open("/services")}>
          <Activity />
          {w("服务详情")}
        </Button>
        <Button variant="ghost" onClick={() => void open("/settings/startup")}>
          <Settings />
          {w("软件设置")}
        </Button>
        <Separator />
        <Button variant="ghost" onClick={() => void desktop("quit")}>
          <LogOut />
          {w("退出桌面软件")}
        </Button>
      </div>
    </div>
  );
}
