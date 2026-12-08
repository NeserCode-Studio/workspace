import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  Link,
  Navigate,
  Route,
  Routes,
  useBlocker,
  useLocation,
  useNavigate,
  useParams,
} from "react-router";
import {
  BookOpen,
  FolderKanban,
  LayoutDashboard,
  ListTodo,
  Network,
  ShieldCheck,
  Activity,
  Server,
  Settings,
  Search,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { listen } from "@tauri-apps/api/event";
import { ScrollArea } from "@/components/ui/scroll-area";
import {
  SidebarProvider,
  Sidebar,
  SidebarHeader,
  SidebarContent,
  SidebarGroup,
  SidebarMenu,
  SidebarMenuItem,
  SidebarMenuButton,
  SidebarFooter,
  SidebarInset,
  SidebarTrigger,
} from "@/components/ui/sidebar";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import {
  desktop,
  service,
  getServiceStateLabels,
  type DesktopPreferences,
  type RegisteredProject,
} from "@/lib/desktop-api";
import { errorText, request, scoped, type Session } from "@/lib/plan-api";
import { readState, safeRoute, stateKey, writeState } from "@/lib/route-state";
import { SearchCombobox } from "./controls";
import { ServicePage, SettingsPage } from "./DesktopPages";
import { useServiceStatus } from "./useServiceStatus";
import ProjectCenter from "./ProjectCenter";
import DocumentList from "./DocumentList";
import OperationReviews from "./OperationReviews";
import DocumentEditor from "./DocumentEditor";
import { useRouteMemory } from "./useRouteMemory";
import { useSelectedProject } from "./useSelectedProject";
import { TaskList, TaskRoute } from "./TaskPages";
import BackToTop from "./BackToTop";
import "../workspace.css";

const Overview = lazy(() => import("./Overview"));
const GraphView = lazy(() => import("./GraphView"));
const AgentActivity = lazy(() => import("./AgentActivity"));
const AgentView = lazy(() => import("./AgentView"));
const RetrievalView = lazy(() => import("./RetrievalView"));
const ModelsView = lazy(() => import("./ModelsView"));
const MaintenancePage = lazy(() => import("./MaintenancePage"));
const ProposalPages = lazy(() => import("./ProposalPages"));
const Relations = lazy(() => import("./Relations"));
const Events = lazy(() => import("./Events"));
const RevisionReader = lazy(() => import("./RevisionReader"));
const RevisionCompare = lazy(() => import("./RevisionCompare"));
const ReviewInbox = lazy(() => import("./ReviewInbox"));
const PermissionsPage = lazy(() => import("./PermissionsPage"));

const getProjectLinks = () =>
  [
    ["overview", w("概览"), LayoutDashboard],
    ["documents", w("资料"), BookOpen],
    ["tasks", w("任务"), ListTodo],
    ["graph", w("关系图"), Network],
    ["reviews", w("审批"), ShieldCheck],
    ["activity", w("活动"), Activity],
    ["search", w("搜索"), Search],
    ["settings/permissions", w("权限与保护"), ShieldCheck],
    ["settings/models", w("模型与索引"), Settings],
    ["settings/storage", w("存储与绑定"), FolderKanban],
    ["settings/agent", w("Agent 工作台"), Server],
    ["relations", w("关系管理"), Network],
    ["events", w("变更记录"), Activity],
  ] as const;

function RouteContent({
  scope,
  children,
}: {
  scope: string;
  children: React.ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useRouteMemory(scope, ref);
  return (
    <div ref={ref} className="relative flex min-h-0 min-w-0 flex-1 flex-col">
      <ScrollArea className="min-h-0 min-w-0 flex-1 [&>[data-slot=scroll-area-viewport]>div]:!block">
        <div className="plan-workspace mx-auto max-w-[1440px] p-3 lg:p-5">
          {children}
        </div>
      </ScrollArea>
      <BackToTop container={ref} />
    </div>
  );
}

export default function WorkspaceShell() {
  const w = useWorkspaceI18n();
  const navigate = useNavigate();
  const location = useLocation();
  const routeProjectKey = /^\/projects\/([^/]+)/.exec(location.pathname)?.[1];
  const projectKey = useSelectedProject(routeProjectKey);
  const [projects, setProjects] = useState<RegisteredProject[]>([]);
  const [error, setError] = useState("");
  const { status } = useServiceStatus();
  useEffect(() => {
    let disposed = false;
    const token = crypto.randomUUID();
    const subscription = listen<string>(
      "desktop-close-requested",
      ({ payload }) => {
        window.dispatchEvent(
          new CustomEvent("workspace-close-requested", {
            detail: payload === "quit",
            cancelable: true,
          })
        );
      }
    );
    void subscription
      .then(async (unlisten) => {
        if (disposed) return unlisten();
        await desktop("close_guard", { token, ready: true });
        if (disposed) await desktop("close_guard", { token, ready: false });
      })
      .catch(() => {});
    return () => {
      disposed = true;
      void desktop("close_guard", { token, ready: false }).catch(() => {});
      void subscription.then((unlisten) => unlisten()).catch(() => {});
    };
  }, []);
  useEffect(() => {
    const close = (event: Event) => {
      if (event.defaultPrevented) return;
      void desktop("finish_close", {
        quit: (event as CustomEvent<boolean>).detail,
      });
    };
    // Bubble after the project guard has decided whether an editing session may close.
    window.addEventListener("workspace-close-requested", close);
    return () => window.removeEventListener("workspace-close-requested", close);
  }, []);
  const refresh = useCallback(() => {
    void service<RegisteredProject[]>("projects")
      .then((value) => {
        setProjects(value);
        setError("");
      })
      .catch((error) => setError(errorText(error)));
  }, []);
  useEffect(() => {
    refresh();
  }, [refresh, status?.instance_id, status?.state]);
  const current = projects.find(
    (project) => project.project_key === projectKey
  );
  const booted = useRef(false);
  useEffect(() => {
    if (booted.current) return;
    booted.current = true;
    const initial = location.pathname;
    if (initial !== "/") return;
    void desktop<DesktopPreferences>("settings")
      .then((settings) => {
        const target = readState<unknown>(
          localStorage,
          stateKey("desktop", "last-route"),
          null
        );
        if (window.location.pathname !== initial) return;
        navigate(
          settings.restore_last_route && safeRoute(target)
            ? target
            : "/projects",
          { replace: true }
        );
      })
      .catch(() => navigate("/projects", { replace: true }));
  }, [location.pathname, navigate]);
  useEffect(() => {
    const path = location.pathname + location.search;
    if (safeRoute(path))
      writeState(localStorage, stateKey("desktop", "last-route"), path);
  }, [location.pathname, location.search]);
  return (
    <SidebarProvider
      className="h-full min-h-0"
      style={{ "--sidebar-width": "13rem" } as React.CSSProperties}
    >
      <Sidebar collapsible="icon" className="top-9 h-[calc(100svh-2.25rem)]">
        <SidebarHeader className="group-data-[collapsible=icon]:p-2">
          <div className="hidden group-data-[collapsible=icon]:block">
            <SearchCombobox
              label={
                current ? w("切换项目：{0}", [current.name]) : w("切换项目")
              }
              placeholder={w("选择项目")}
              value={projectKey ?? ""}
              compactIcon={<FolderKanban className="size-4" />}
              groups={[
                {
                  label: w("项目"),
                  items: projects.map((project) => ({
                    value: project.project_key,
                    label: project.name,
                    detail: project.project_id,
                  })),
                },
              ]}
              onValueChange={(key) => navigate(`/projects/${key}/overview`)}
            />
          </div>
          <div className="min-w-0 group-data-[collapsible=icon]:hidden">
            <SearchCombobox
              label={w("切换项目")}
              placeholder={w("选择项目")}
              value={projectKey ?? ""}
              groups={[
                {
                  label: w("项目"),
                  items: projects.map((project) => ({
                    value: project.project_key,
                    label: project.name,
                    detail: project.archived ? w("已归档") : project.project_id,
                  })),
                },
              ]}
              onValueChange={(key) => navigate(`/projects/${key}/overview`)}
            />
          </div>
        </SidebarHeader>
        <SidebarContent className="overflow-hidden">
          <ScrollArea className="min-h-0 flex-1 [&>[data-slot=scroll-area-viewport]>div]:!block">
            <SidebarGroup>
              <SidebarMenu>
                <SidebarMenuItem>
                  <SidebarMenuButton
                    asChild
                    isActive={location.pathname === "/projects"}
                    tooltip={w("项目中心")}
                  >
                    <Link to="/projects">
                      <FolderKanban />
                      <span>{w("项目中心")}</span>
                    </Link>
                  </SidebarMenuButton>
                </SidebarMenuItem>
                <SidebarMenuItem>
                  <SidebarMenuButton
                    asChild
                    isActive={location.pathname === "/reviews"}
                    tooltip={w("审批收件箱")}
                  >
                    <Link to="/reviews">
                      <ShieldCheck />
                      <span>{w("审批收件箱")}</span>
                    </Link>
                  </SidebarMenuButton>
                </SidebarMenuItem>
              </SidebarMenu>
            </SidebarGroup>
            {projectKey && (
              <SidebarGroup>
                <SidebarMenu>
                  {getProjectLinks().map(([path, label, Icon]) => (
                    <SidebarMenuItem key={path}>
                      <SidebarMenuButton
                        asChild
                        tooltip={label}
                        isActive={location.pathname.startsWith(
                          `/projects/${projectKey}/${path}`
                        )}
                      >
                        <Link to={`/projects/${projectKey}/${path}`}>
                          <Icon />
                          <span>{label}</span>
                        </Link>
                      </SidebarMenuButton>
                    </SidebarMenuItem>
                  ))}
                </SidebarMenu>
              </SidebarGroup>
            )}
          </ScrollArea>
        </SidebarContent>
        <SidebarFooter>
          <SidebarMenu>
            <SidebarMenuItem>
              <SidebarMenuButton
                asChild
                tooltip={w("服务")}
                isActive={location.pathname === "/services"}
              >
                <Link to="/services">
                  <Server />
                  <span>
                    {w("服务 ·")}{" "}
                    {status
                      ? getServiceStateLabels()[status.state]
                      : w("连接中")}
                  </span>
                </Link>
              </SidebarMenuButton>
            </SidebarMenuItem>
            <SidebarMenuItem>
              <SidebarMenuButton
                asChild
                tooltip={w("软件设置")}
                isActive={location.pathname.startsWith("/settings")}
              >
                <Link to="/settings/startup">
                  <Settings />
                  <span>{w("软件设置")}</span>
                </Link>
              </SidebarMenuButton>
            </SidebarMenuItem>
          </SidebarMenu>
        </SidebarFooter>
      </Sidebar>
      <SidebarInset className="h-full min-h-0 min-w-0 overflow-hidden">
        <header className="flex h-10 shrink-0 items-center gap-2 border-b px-3">
          <SidebarTrigger />
          <span className="text-muted-foreground truncate text-sm">
            {current?.name ?? "Workspace"}
          </span>
          {current?.archived && (
            <span className="text-muted-foreground text-xs">
              {w("已归档 · 只读")}
            </span>
          )}
        </header>
        <Routes>
          <Route
            path="/projects/:projectKey/*"
            element={<ProjectRoute projects={projects} registryError={error} />}
          />
          <Route
            path="*"
            element={
              <RouteContent scope="desktop">
                <Routes>
                  <Route
                    path="/"
                    element={<p role="status">{w("正在恢复工作区…")}</p>}
                  />
                  <Route
                    path="/projects"
                    element={
                      <ProjectCenter
                        projects={projects}
                        error={error}
                        refresh={refresh}
                        onCreated={(key) => {
                          refresh();
                          navigate(`/projects/${key}/overview`);
                        }}
                      />
                    }
                  />
                  <Route
                    path="/services"
                    element={<ServicePage onChanged={refresh} />}
                  />
                  <Route
                    path="/reviews"
                    element={
                      <Suspense
                        fallback={
                          <p role="status">{w("正在加载审批收件箱…")}</p>
                        }
                      >
                        <ReviewInbox projects={projects} />
                      </Suspense>
                    }
                  />
                  <Route path="/settings/:section" element={<SettingsPage />} />
                  <Route
                    path="/settings"
                    element={<Navigate to="/settings/startup" replace />}
                  />
                  <Route
                    path="*"
                    element={<Navigate to="/projects" replace />}
                  />
                </Routes>
              </RouteContent>
            }
          />
        </Routes>
      </SidebarInset>
    </SidebarProvider>
  );
}

function ProjectRoute({
  projects,
  registryError,
}: {
  projects: RegisteredProject[];
  registryError: string;
}) {
  const w = useWorkspaceI18n();
  const { projectKey = "" } = useParams();
  const [session, setSession] = useState<Session | null>(null);
  const [error, setError] = useState("");
  const [epoch, setEpoch] = useState(0);
  const project = projects.find(
    (project) => project.project_key === projectKey
  );
  const vault = project?.vault;
  const projectId = project?.project_id;
  useEffect(() => {
    let live = true;
    let opened: Session | null = null;
    setSession(null);
    setError("");
    if (!vault || !projectId) return;
    void request<Session>("open", {
      vault,
      project_id: projectId,
    })
      .then((value) => {
        opened = value;
        if (live) setSession(value);
        else void scoped(value.session, "close").catch(() => {});
      })
      .catch((error) => {
        if (live) setError(errorText(error));
      });
    return () => {
      live = false;
      if (opened) void scoped(opened.session, "close").catch(() => {});
    };
  }, [projectKey, vault, projectId, epoch]);
  return (
    <RouteContent scope={projectKey}>
      {session?.project_key === projectKey ? (
        <ProjectWorkspace key={projectKey} current={session} />
      ) : (
        <section className="plan-empty">
          <h1>
            {error || registryError ? w("项目暂时无法打开") : w("正在连接项目")}
          </h1>
          {(error || registryError) && (
            <>
              <Hint error>{error || registryError}</Hint>
              <Button
                variant="outline"
                onClick={() => setEpoch((value) => value + 1)}
              >
                {w("重新连接")}
              </Button>
            </>
          )}
          {!project && !registryError && (
            <p>{w("请返回项目中心确认项目已注册。")}</p>
          )}
          <Button asChild variant="link">
            <Link to="/projects">{w("项目中心")}</Link>
          </Button>
        </section>
      )}
    </RouteContent>
  );
}

function ProjectWorkspace({ current }: { current: Session }) {
  const w = useWorkspaceI18n();
  const navigate = useNavigate();
  const location = useLocation();
  const base = `/projects/${current.project_key}`;
  const [busy, setBusy] = useState(false);
  const dirtyRef = useRef(false);
  const busyRef = useRef(false);
  const reportDirty = useCallback((value: boolean) => {
    dirtyRef.current = value;
  }, []);
  const reportBusy = useCallback((value: boolean) => {
    busyRef.current = value;
    setBusy(value);
  }, []);
  const [pending, setPending] = useState<(() => void) | null>(null);
  const blocker = useBlocker(
    ({ currentLocation, nextLocation }) =>
      (dirtyRef.current || busyRef.current) &&
      currentLocation.pathname !== nextLocation.pathname
  );
  const guard = useCallback((action: () => void) => {
    if (busyRef.current) return;
    if (dirtyRef.current) setPending(() => action);
    else action();
  }, []);
  useEffect(() => {
    const close = (event: Event) => {
      if (!dirtyRef.current && !busyRef.current) return;
      event.preventDefault();
      const quit = (event as CustomEvent<boolean>).detail;
      setPending(() => () => {
        void desktop("finish_close", { quit });
      });
    };
    window.addEventListener("workspace-close-requested", close, {
      capture: true,
    });
    return () =>
      window.removeEventListener("workspace-close-requested", close, {
        capture: true,
      });
  }, []);
  const open = (id: string | null) =>
    navigate(
      id
        ? `${base}/documents/${encodeURIComponent(id)}`
        : `${base}/documents/new/edit`
    );
  useEffect(() => {
    reportDirty(false);
  }, [location.pathname, reportDirty]);
  useEffect(() => {
    const warn = (event: BeforeUnloadEvent) => {
      if (dirtyRef.current || busyRef.current) event.preventDefault();
    };
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, []);
  const shared = {
    session: current.session,
    onBusy: reportBusy,
    onDirty: reportDirty,
    guard,
  };
  return (
    <>
      <Suspense fallback={<p role="status">{w("正在加载页面…")}</p>}>
        <Routes>
          <Route
            path="overview"
            element={
              <Overview
                {...shared}
                navigate={(view, id, status) =>
                  navigate(
                    `${base}/${view === "knowledge" ? "documents" : view}${id ? `/${encodeURIComponent(id)}` : ""}${status ? `?status=${status}` : ""}`
                  )
                }
                onOpenDocument={open}
              />
            }
          />
          <Route
            path="documents"
            element={<DocumentList session={current.session} base={base} />}
          />
          <Route
            path="documents/:documentId/compare"
            element={<RevisionCompare session={current.session} />}
          />
          <Route
            path="documents/:documentId/revisions/:revision"
            element={<RevisionRoute current={current} {...shared} />}
          />
          <Route
            path="documents/:documentId/*"
            element={<DocumentRoute current={current} {...shared} />}
          />
          <Route
            path="tasks"
            element={<TaskList session={current.session} base={base} />}
          />
          <Route
            path="tasks/:taskId/*"
            element={<TaskRoute {...shared} base={base} />}
          />
          <Route
            path="graph"
            element={<GraphView {...shared} onOpen={open} />}
          />
          <Route
            path="reviews"
            element={
              <OperationReviews
                projectKey={current.project_key}
                onBusy={reportBusy}
                onDirty={reportDirty}
              />
            }
          />
          <Route
            path="reviews/operations/:intentId"
            element={
              <OperationReviews
                projectKey={current.project_key}
                onBusy={reportBusy}
                onDirty={reportDirty}
              />
            }
          />
          <Route
            path="reviews/proposals"
            element={<ProposalPages {...shared} base={base} />}
          />
          <Route
            path="reviews/proposals/:proposalId"
            element={<ProposalPages {...shared} base={base} />}
          />
          <Route
            path="activity"
            element={<AgentActivity session={current.session} />}
          />
          <Route
            path="activity/:activityId"
            element={<AgentActivity session={current.session} />}
          />
          <Route
            path="search"
            element={
              <RetrievalView
                session={current.session}
                onBusy={reportBusy}
                onOpen={open}
              />
            }
          />
          <Route
            path="settings/permissions"
            element={
              <PermissionsPage
                projectKey={current.project_key}
                onBusy={reportBusy}
              />
            }
          />
          <Route
            path="settings/models"
            element={
              <ModelsView
                {...shared}
                allowCloud={current.project.allow_cloud}
              />
            }
          />
          <Route
            path="settings/storage"
            element={
              <MaintenancePage
                projectKey={current.project_key}
                onBusy={reportBusy}
              />
            }
          />
          <Route
            path="settings/agent"
            element={<AgentView {...shared} onOpen={open} />}
          />
          <Route
            path="settings/storage/jobs/:jobId"
            element={
              <MaintenancePage
                projectKey={current.project_key}
                onBusy={reportBusy}
              />
            }
          />
          <Route
            path="settings/storage/jobs/:jobId/documents/:rowId"
            element={
              <MaintenancePage
                projectKey={current.project_key}
                onBusy={reportBusy}
              />
            }
          />
          <Route path="relations" element={<Relations {...shared} />} />
          <Route path="events" element={<Events session={current.session} />} />
          <Route
            path="*"
            element={<Navigate to={`${base}/overview`} replace />}
          />
        </Routes>
      </Suspense>
      <AlertDialog
        open={!!pending || blocker.state === "blocked"}
        onOpenChange={(open) => {
          if (!open) {
            setPending(null);
            if (blocker.state === "blocked") blocker.reset();
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {busy ? w("正在处理操作") : w("离开当前编辑？")}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {busy
                ? w("操作结束后再切换页面。")
                : w(
                    "未提交内容不会写入项目库。已保存的本机草稿可在编辑页恢复。"
                  )}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{w("留在当前页")}</AlertDialogCancel>
            <AlertDialogAction
              disabled={busy}
              onClick={(event) => {
                event.preventDefault();
                const action = pending;
                setPending(null);
                reportDirty(false);
                if (blocker.state === "blocked") blocker.proceed();
                else action?.();
              }}
            >
              {w("离开页面")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}

function DocumentRoute({
  current,
  ...shared
}: {
  current: Session;
  session: string;
  onBusy: (busy: boolean) => void;
  onDirty: (dirty: boolean) => void;
  guard: (action: () => void) => void;
}) {
  const { documentId = "" } = useParams();
  const location = useLocation();
  const navigate = useNavigate();
  const base = `/projects/${current.project_key}/documents`;
  return (
    <DocumentEditor
      key={location.pathname}
      {...shared}
      id={documentId === "new" ? null : documentId}
      projectKey={current.project_key}
      routeEditing={location.pathname.endsWith("/edit")}
      initialKind={new URLSearchParams(location.search).get("kind") ?? "design"}
      onEdit={() => navigate(`${base}/${documentId}/edit`)}
      onOpenRevision={(revision) =>
        navigate(`${base}/${documentId}/revisions/${revision}`)
      }
      onOpenCompare={(from, to) =>
        navigate(`${base}/${documentId}/compare?from=${from}&to=${to}`)
      }
      onCancel={() =>
        navigate(`${base}/${documentId === "new" ? "" : documentId}`)
      }
      onSaved={(id) => navigate(`${base}/${id}`)}
    />
  );
}

function RevisionRoute({
  current,
  ...shared
}: {
  current: Session;
  onBusy: (busy: boolean) => void;
  onDirty: (dirty: boolean) => void;
  guard: (action: () => void) => void;
}) {
  const w = useWorkspaceI18n();
  const { documentId = "", revision = "" } = useParams();
  const navigate = useNavigate();
  const number = Number(revision);
  if (!Number.isSafeInteger(number) || number < 1)
    return <p role="alert">{w("无效的固定修订。")}</p>;
  return (
    <RevisionReader
      key={`${documentId}/${number}`}
      session={current.session}
      id={documentId}
      projectKey={current.project_key}
      revision={number}
      onCompare={(from, to) =>
        navigate(
          `/projects/${current.project_key}/documents/${encodeURIComponent(documentId)}/compare?from=${from}&to=${to}`
        )
      }
      onEdit={(id) =>
        navigate(
          `/projects/${current.project_key}/documents/${encodeURIComponent(id)}`
        )
      }
      review={shared}
    />
  );
}
