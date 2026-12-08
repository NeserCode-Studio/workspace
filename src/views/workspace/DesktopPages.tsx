import { formatWorkspaceDate } from "@/lib/workspace-i18n";
import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useEffect, useState } from "react";
import { Link, useLocation, useNavigate, useParams } from "react-router";
import {
  Play,
  RefreshCw,
  Square,
  Pause,
  Settings2,
  FileText,
} from "lucide-react";
import { toast } from "sonner";
import { ActionDialog } from "./controls";
import { Hint, IconAction } from "./feedback";
import TablePager from "./TablePager";
import { usePageQuery } from "./usePageQuery";
import { useTableLayout } from "./TableLayout";
import GeneralSettings from "./GeneralSettings";
import SettingsSearch from "./SettingsSearch";
import { recordSettingChange, settingsFeatures } from "@/lib/settings-search";
import { Tabs, TabsList, TabsTrigger, TabsContent } from "@/components/ui/tabs";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Switch } from "@/components/ui/switch";
import { Label } from "@/components/ui/label";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import {
  desktop,
  service,
  getServiceStateLabels,
  type DesktopPreferences,
  type ServiceStatus,
} from "@/lib/desktop-api";
import { errorText } from "@/lib/plan-api";
import { useServiceStatus } from "./useServiceStatus";
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogCancel,
  AlertDialogAction,
} from "@/components/ui/alert-dialog";

export function ServicePage({ onChanged }: { onChanged: () => void }) {
  const w = useWorkspaceI18n();
  const { status, error: readError, refresh } = useServiceStatus();
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [events, setEvents] = useState<
    {
      sequence: number;
      kind: string;
      created_at: number;
      payload: Record<string, unknown>;
    }[]
  >([]);
  const [detail, setDetail] = useState<(typeof events)[number] | null>(null);
  const [page, setPage] = usePageQuery();
  const currentPage = Math.min(
    page,
    Math.max(0, Math.ceil(events.length / 20) - 1)
  );
  const [epoch, setEpoch] = useState(0);
  const layout = useTableLayout("desktop", "service-events", [
    { id: "event", label: w("事件"), width: 240 },
    { id: "object", label: w("对象"), width: 300 },
    { id: "time", label: w("时间"), width: 200 },
    { id: "detail", label: w("详情"), width: 80 },
  ]);
  const serviceState = status?.state;
  const instance = status?.instance_id;
  useEffect(() => {
    if (!serviceState || serviceState === "stopped") return;
    let live = true;
    const load = () =>
      service<{ items: typeof events }>("events", { since: 0, recent: true })
        .then((value) => {
          if (live) {
            setEvents(value.items.sort((a, b) => b.sequence - a.sequence));
            setError("");
          }
        })
        .catch((error) => {
          if (live) setError(errorText(error));
        });
    void load();
    const timer = setInterval(() => void load(), 5000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [instance, serviceState, epoch]);
  async function control(action: string) {
    if (busy) return;
    setBusy(action);
    setError("");
    try {
      if (action === "pause")
        await service("pause", { paused: status?.state !== "write_paused" });
      else await desktop("control", { action });
      await refresh();
      onChanged();
      toast.success(w("服务操作已完成"));
    } catch (error) {
      toast.error(errorText(error));
    } finally {
      setBusy("");
    }
  }
  return (
    <div className="grid min-w-0 gap-3">
      <header className="flex items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold">{w("Agent 服务")}</h1>
          <p className="text-muted-foreground text-sm">
            {w("后台独立运行。关闭桌面软件后仍可供 Agent 连接。")}
          </p>
        </div>
        <Badge variant="outline">
          {status ? getServiceStateLabels()[status.state] : w("正在连接")}
        </Badge>
      </header>
      <section
        className="flex flex-wrap items-center gap-1"
        aria-label={w("服务操作")}
      >
        <IconAction
          label={busy === "start" ? w("正在启动") : w("启动服务")}
          disabled={!!busy || !status || status.state !== "stopped"}
          onClick={() => void control("start")}
        >
          <Play />
        </IconAction>
        <IconAction
          label={busy === "stop" ? w("正在停止") : w("停止服务")}
          disabled={!!busy || !status || status.state === "stopped"}
          onClick={() => void control("stop")}
        >
          <Square />
        </IconAction>
        <IconAction
          label={busy === "restart" ? w("正在重启") : w("重启服务")}
          disabled={!!busy || !status || status.state === "stopped"}
          onClick={() => void control("restart")}
        >
          <RefreshCw />
        </IconAction>
        <IconAction
          label={
            status?.state === "write_paused" ? w("恢复写入") : w("暂停写入")
          }
          disabled={
            !!busy ||
            !status ||
            !["running", "write_paused"].includes(status.state)
          }
          onClick={() => void control("pause")}
        >
          <Pause />
        </IconAction>
        <Hint>
          {w(
            "服务独立运行，退出桌面不停止服务。手动停止后，刷新或重连不会启动服务。"
          )}
        </Hint>
        {(error ||
          readError ||
          status?.startup_error ||
          status?.settings_error) && (
          <Hint error>
            {error ||
              readError ||
              status?.startup_error?.message ||
              status?.settings_error?.message}
          </Hint>
        )}
        <IconAction label={w("启动行为设置")} asChild>
          <Link to="/settings/startup">
            <Settings2 />
          </Link>
        </IconAction>
        <span className="text-muted-foreground ml-auto text-sm">
          {w("处理中")}
          {status?.active_requests ?? 0} {w("项")}
        </span>
      </section>
      <section>
        <div className="plan-table-toolbar mb-2">
          <h2 className="mr-auto font-medium">{w("服务记录")}</h2>
          <IconAction
            label={w("刷新服务记录")}
            onClick={() => setEpoch((value) => value + 1)}
          >
            <RefreshCw />
          </IconAction>
          {layout.controls}
          <TablePager
            jump={{
              current: currentPage + 1,
              total: Math.ceil(events.length / 20),
              onJump: (page) => setPage(page - 1),
            }}
            label={`${currentPage + 1}/${Math.max(1, Math.ceil(events.length / 20))}`}
            previous={() => setPage(Math.max(0, currentPage - 1))}
            next={() => setPage(currentPage + 1)}
            previousDisabled={currentPage === 0}
            nextDisabled={(currentPage + 1) * 20 >= events.length}
          />
        </div>
        <Table style={layout.style}>
          {layout.colgroup}
          <TableHeader>
            <TableRow>
              <TableHead>{w("事件")}</TableHead>
              <TableHead>{w("对象")}</TableHead>
              <TableHead>{w("时间")}</TableHead>
              <TableHead>
                <span className="sr-only">{w("详情")}</span>
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {events
              .slice(currentPage * 20, (currentPage + 1) * 20)
              .map((event) => (
                <TableRow key={event.sequence}>
                  <TableCell>
                    {(
                      {
                        project_registered: w("注册项目"),
                        project_lifecycle: w("变更项目状态"),
                        credential_revoked: w("撤销 Agent 权限"),
                        writes_paused: w("变更写入状态"),
                      } as Record<string, string>
                    )[event.kind] ?? event.kind}
                  </TableCell>
                  <TableCell className="text-muted-foreground">
                    {String(
                      event.payload?.project_id ??
                        event.payload?.project_key ??
                        event.payload?.principal_id ??
                        w("服务")
                    )}
                  </TableCell>
                  <TableCell>
                    {formatWorkspaceDate(event.created_at * 1000)}
                  </TableCell>
                  <TableCell>
                    <IconAction
                      label={w("查看记录详情")}
                      onClick={() => setDetail(event)}
                    >
                      <FileText />
                    </IconAction>
                  </TableCell>
                </TableRow>
              ))}
            {!events.length && (
              <TableRow>
                <TableCell
                  colSpan={4}
                  className="text-muted-foreground h-24 text-center"
                >
                  {w("暂无服务记录")}
                </TableCell>
              </TableRow>
            )}
          </TableBody>
        </Table>
      </section>
      <ActionDialog
        title={w("服务记录详情")}
        description={w("事件 #{0} · {1}", [
          detail?.sequence ?? "",
          detail?.kind ?? "",
        ])}
        open={!!detail}
        onOpenChange={(open) => {
          if (!open) setDetail(null);
        }}
      >
        <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-2 text-sm">
          <dt>{w("时间")}</dt>
          <dd>{detail && formatWorkspaceDate(detail.created_at * 1000)}</dd>
          {Object.entries(detail?.payload ?? {}).map(([key, value]) => (
            <div key={key} className="contents">
              <dt className="text-muted-foreground break-all">{key}</dt>
              <dd className="min-w-0 break-all whitespace-pre-wrap">
                {typeof value === "object"
                  ? JSON.stringify(value, null, 2)
                  : String(value)}
              </dd>
            </div>
          ))}
        </dl>
      </ActionDialog>
    </div>
  );
}

const getSettings = () =>
  [
    [
      "start_service_with_app",
      w("随软件启动服务"),
      w("软件启动时启动 Agent 服务；关闭软件后服务继续运行。"),
    ],
    [
      "launch_at_login",
      w("开机启动"),
      w("登录 Windows 后启动桌面软件。是否启动服务由上方开关决定。"),
    ],
    [
      "keep_tray",
      w("关闭窗口后保留托盘"),
      w("关闭主窗口时收起到托盘，可从托盘重新打开。"),
    ],
    [
      "restore_last_route",
      w("启动时恢复上次页面"),
      w(
        "重新打开上次工作位置。关闭时默认进入项目中心，已保存的视图状态仍保留。"
      ),
    ],
  ] as const;

export function SettingsPage() {
  const w = useWorkspaceI18n();
  const { section = "startup" } = useParams();
  const navigate = useNavigate();
  const location = useLocation();
  const [value, setValue] = useState<DesktopPreferences | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    const id = new URLSearchParams(location.search).get("focus");
    const feature = settingsFeatures.find(
      (item) => item.id === id && item.section === section
    );
    if (!feature) return;
    const frame = requestAnimationFrame(() => {
      const element = document.getElementById(feature.target);
      element?.scrollIntoView({ block: "nearest" });
      element?.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(frame);
  }, [location.key, location.search, section, value]);
  const setNotice = (value: string) => {
    if (value) toast.success(value);
  };
  const [draftRemoval, setDraftRemoval] = useState<
    [string, string | null][] | null
  >(null);
  useEffect(() => {
    let live = true;
    void desktop<DesktopPreferences>("settings")
      .then((value) => {
        if (live) setValue(value);
      })
      .catch((error) => {
        if (live) setError(errorText(error));
      });
    void desktop<ServiceStatus>("status")
      .then((status) => {
        if (live && status.settings_error)
          setError(status.settings_error.message);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  async function update(
    key: ReturnType<typeof getSettings>[number][0],
    checked: boolean
  ) {
    if (!value || busy) return;
    setBusy(true);
    setError("");
    try {
      setValue(
        await desktop("save_settings", {
          settings: { ...value, [key]: checked },
        })
      );
      recordSettingChange(key);
      toast.success(w("设置已保存"));
    } catch (error) {
      toast.error(errorText(error));
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="mx-auto grid max-w-3xl gap-4">
      <header className="plan-title">
        <h1 className="text-xl font-semibold">{w("软件设置")}</h1>
        <Hint>{w("设置保存在本机，项目权限和模型在各项目中管理。")}</Hint>
        {error && <Hint error>{error}</Hint>}
      </header>
      <Tabs
        value={section}
        onValueChange={(section) => navigate(`/settings/${section}`)}
      >
        <div className="flex min-w-0 items-center justify-between gap-2">
          <TabsList
            aria-label={w("设置分区")}
            className="h-auto min-w-0 flex-wrap justify-start"
          >
            <TabsTrigger value="general">{w("常规")}</TabsTrigger>
            <TabsTrigger value="startup">{w("启动与窗口")}</TabsTrigger>
            <TabsTrigger value="storage">{w("本机状态")}</TabsTrigger>
          </TabsList>
          <SettingsSearch />
        </div>
        <TabsContent value={section}>
          {section === "general" ? (
            <GeneralSettings />
          ) : section !== "storage" ? (
            <div className="divide-y">
              {getSettings().map(([key, title, description]) => (
                <div key={key} className="plan-setting-row">
                  <div className="flex items-center gap-1">
                    <Label htmlFor={key}>{title}</Label>
                    <Hint>{description}</Hint>
                  </div>
                  <Switch
                    id={key}
                    checked={value?.[key] ?? false}
                    disabled={!value || busy}
                    onCheckedChange={(checked) => void update(key, checked)}
                  />
                </div>
              ))}
            </div>
          ) : (
            <section className="grid gap-3">
              <h2 className="font-medium">{w("页面状态")}</h2>
              <p className="text-muted-foreground text-sm">
                {w(
                  "保存筛选、阅读位置和图形布局。未提交草稿单独保存，清理页面状态不会删除草稿或项目资料。"
                )}
              </p>
              <Button
                id="clear-page-state"
                className="w-fit"
                variant="outline"
                onClick={() => {
                  const keys = Object.keys(localStorage).filter(
                    (key) =>
                      key.startsWith("workspace.ui.v2.") &&
                      !key.includes('"draft"')
                  );
                  keys.forEach((key) => localStorage.removeItem(key));
                  Object.keys(sessionStorage)
                    .filter(
                      (key) =>
                        key.startsWith("workspace.ui.v2.") &&
                        !key.includes('"draft"')
                    )
                    .forEach((key) => sessionStorage.removeItem(key));
                  setNotice(w("页面状态已清理，本机草稿保留。"));
                  recordSettingChange("page-state");
                }}
              >
                {w("清理页面状态")}
              </Button>
              <Button
                id="clear-local-drafts"
                className="w-fit"
                variant="outline"
                onClick={() =>
                  setDraftRemoval(
                    Object.keys(localStorage)
                      .filter(
                        (key) =>
                          key.startsWith("workspace.ui.v2.") &&
                          key.includes('"draft"')
                      )
                      .map((key) => [key, localStorage.getItem(key)])
                  )
                }
              >
                {w("清理本机草稿…")}
              </Button>
            </section>
          )}
        </TabsContent>
      </Tabs>
      <AlertDialog
        open={draftRemoval !== null}
        onOpenChange={(open) => {
          if (!open) setDraftRemoval(null);
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {w("删除")}
              {draftRemoval?.length ?? 0} {w("份本机草稿？")}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {w(
                "包括本机各项目的正文、任务、关系、参数和意见草稿。项目库正文与历史不受影响，删除后无法恢复这些未提交输入。"
              )}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{w("保留草稿")}</AlertDialogCancel>
            <AlertDialogAction
              onClick={() => {
                let removed = 0;
                for (const [key, raw] of draftRemoval ?? [])
                  if (localStorage.getItem(key) === raw) {
                    localStorage.removeItem(key);
                    removed++;
                  }
                setNotice(
                  w("已删除 {0} 份草稿；确认期间发生变化的草稿保留。", [
                    removed,
                  ])
                );
                setDraftRemoval(null);
                recordSettingChange("drafts");
              }}
            >
              {w("删除这些草稿")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
