import { Button } from "@/components/ui/button";
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { useBlocker, useSearchParams } from "react-router";
import { BookOpen, Plus, ArrowLeft } from "lucide-react";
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
import { errorText, scoped, type Session, type Summary } from "@/lib/plan-api";
import { workspaceIdentity } from "@/lib/workspace-navigation";
import ProjectGate from "./workspace/ProjectGate";
import DocumentEditor from "./workspace/DocumentEditor";
import PlanCatalog from "./workspace/PlanCatalog";
import Relations from "./workspace/Relations";
import Maintenance from "./workspace/Maintenance";
import Events from "./workspace/Events";
import WorkspaceNavigation from "./workspace/WorkspaceNavigation";
import "./workspace.css";

const GraphView = lazy(() => import("./workspace/GraphView"));
const Overview = lazy(() => import("./workspace/Overview"));
const TasksView = lazy(() => import("./workspace/TasksView"));
const AgentView = lazy(() => import("./workspace/AgentView"));
const AgentActivity = lazy(() => import("./workspace/AgentActivity"));
const RetrievalView = lazy(() => import("./workspace/RetrievalView"));
const ModelsView = lazy(() => import("./workspace/ModelsView"));
const views = [
  "overview",
  "knowledge",
  "tasks",
  "agent",
  "activity",
  "retrieval",
  "graph",
  "relations",
  "models",
  "maintenance",
  "events",
];

export default function Home() {
  const [current, setCurrent] = useState<Session | null>(null);
  const [params, setParams] = useSearchParams();
  const view = views.includes(params.get("view") ?? "")
    ? params.get("view")!
    : "overview";
  const selected = params.get("doc");
  const creating = params.get("new") === "1";
  const query = params.get("q") ?? "";
  const [selectedDocument, setSelectedDocument] = useState<Summary | null>(
    null
  );
  const [dirty, setDirtyState] = useState(false);
  const [busy, setBusyState] = useState(false);
  const dirtyRef = useRef(false);
  const busyRef = useRef(false);
  const setDirty = useCallback((value: boolean) => {
    dirtyRef.current = value;
    setDirtyState(value);
  }, []);
  const setBusy = useCallback((value: boolean) => {
    busyRef.current = value;
    setBusyState(value);
  }, []);
  const [closing, setClosing] = useState(false);
  const [projectError, setProjectError] = useState("");
  const [pending, setPending] = useState<(() => void) | null>(null);
  const [epoch, setEpoch] = useState(0);
  const blocker = useBlocker(({ currentLocation, nextLocation }) => {
    return (
      (dirtyRef.current || busyRef.current) &&
      workspaceIdentity(currentLocation) !== workspaceIdentity(nextLocation)
    );
  });
  useEffect(() => {
    const session = current?.session;
    return () => {
      if (session) void scoped(session, "close").catch(() => undefined);
    };
  }, [current?.session]);
  const guard = useCallback((action: () => void) => {
    if (busyRef.current) return;
    if (dirtyRef.current) setPending(() => action);
    else action();
  }, []);
  useEffect(() => {
    const warn = (event: BeforeUnloadEvent) => {
      if (dirty || busy) event.preventDefault();
    };
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [dirty, busy]);
  function select(id: string | null, kind?: string) {
    guard(() => {
      setDirty(false);
      setParams({
        view: "knowledge",
        ...(id ? { doc: id } : { new: "1" }),
        ...(!id && kind ? { kind } : {}),
        ...(query ? { q: query } : {}),
      });
      setEpoch((n) => n + 1);
    });
  }
  function saved(id: string) {
    setDirty(false);
    setBusy(false);
    setParams({ view: "knowledge", doc: id });
    setEpoch((n) => n + 1);
  }
  function opened(value: Session) {
    setCurrent(value);
    setParams({ view: "overview" });
    setDirty(false);
    setProjectError("");
  }
  function navigate(nextView: string, taskId?: string, status?: string) {
    if (nextView === view && !taskId && !status) return;
    guard(() => {
      setDirty(false);
      setParams({
        view: nextView,
        ...(taskId ? { task: taskId } : {}),
        ...(status ? { status } : {}),
      });
    });
  }
  return (
    <div
      className="plan-workspace p-2 sm:p-3 lg:px-5"
      inert={closing}
      aria-busy={closing}
    >
      {projectError && (
        <p role="alert" className="plan-error">
          {projectError}
        </p>
      )}
      {!current ? (
        <ProjectGate onOpen={opened} />
      ) : (
        <>
          <header className="plan-heading gap-2 pb-2">
            <div className="flex min-w-0 items-center gap-2">
              <BookOpen className="size-5 shrink-0" aria-hidden="true" />
              <div className="min-w-0">
                <h1
                  className="truncate text-lg leading-tight font-semibold sm:text-xl"
                  title={current.project.name}
                >
                  {current.project.name}
                </h1>
              </div>
            </div>
            <Button
              variant="outline"
              size="sm"
              className="h-7 shrink-0 px-2 text-xs sm:h-8 sm:text-sm"
              disabled={busy}
              onClick={() =>
                guard(() => {
                  setClosing(true);
                  setBusy(true);
                  setProjectError("");
                  void scoped(current.session, "close")
                    .then(() => {
                      setBusy(false);
                      setCurrent(null);
                      setDirty(false);
                      setParams({});
                    })
                    .catch((error) => setProjectError(errorText(error)))
                    .finally(() => {
                      setClosing(false);
                      setBusy(false);
                    });
                })
              }
            >
              <ArrowLeft size={16} aria-hidden="true" />
              切换项目
            </Button>
          </header>
          <WorkspaceNavigation
            view={view}
            busy={busy}
            dirty={dirty}
            navigate={navigate}
          />
          <Suspense
            fallback={
              <section className="plan-section" role="status">
                正在加载功能页面…
              </section>
            }
          >
            {view === "overview" && (
              <Overview
                session={current.session}
                navigate={navigate}
                onBusy={setBusy}
                onDirty={setDirty}
                guard={guard}
                onOpenDocument={(id) =>
                  guard(() => setParams({ view: "knowledge", doc: id }))
                }
              />
            )}
            {view === "tasks" && (
              <TasksView
                key={`${current.session}-${params.get("task") ?? ""}-${params.get("status") ?? ""}`}
                session={current.session}
                onBusy={setBusy}
                onDirty={setDirty}
                guard={guard}
                onOpen={(id) => select(id, "task")}
                initialTaskId={params.get("task")}
                initialStatus={params.get("status") ?? ""}
              />
            )}
            {view === "agent" && (
              <AgentView
                session={current.session}
                onBusy={setBusy}
                onDirty={setDirty}
                guard={guard}
                onOpen={select}
              />
            )}
            {view === "retrieval" && (
              <RetrievalView
                session={current.session}
                onBusy={setBusy}
                onOpen={select}
              />
            )}
            {view === "models" && (
              <ModelsView
                session={current.session}
                allowCloud={current.project.allow_cloud}
                onBusy={setBusy}
                onDirty={setDirty}
                guard={guard}
              />
            )}
          </Suspense>
          {view === "knowledge" && (
            <div className="mx-auto grid w-full max-w-[1480px] gap-2 sm:gap-3">
              <section
                className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-2 sm:grid-cols-[auto_minmax(12rem,28rem)_auto] sm:justify-start"
                aria-label="计划目录"
              >
                <h2 className="col-span-2 sm:col-span-1">计划与设计</h2>
                <PlanCatalog
                  session={current.session}
                  id={selected}
                  selected={selectedDocument}
                  query={query}
                  refresh={epoch}
                  disabled={busy}
                  onSelect={select}
                  onQuery={(query) => {
                    const next = new URLSearchParams(params);
                    if (query) next.set("q", query);
                    else next.delete("q");
                    setParams(next);
                  }}
                />
                <Button
                  size="sm"
                  variant="outline"
                  disabled={busy}
                  onClick={() => select(null)}
                >
                  <Plus size={16} aria-hidden="true" />
                  新建计划
                </Button>
              </section>
              {selected || creating ? (
                <DocumentEditor
                  key={`${current.session}-${selected ?? "new"}-${epoch}`}
                  session={current.session}
                  id={selected}
                  initialKind={params.get("kind") ?? "design"}
                  onRead={setSelectedDocument}
                  onCancel={() =>
                    setParams({
                      view: "knowledge",
                      ...(query ? { q: query } : {}),
                    })
                  }
                  onDirty={setDirty}
                  onSaved={saved}
                  guard={guard}
                  onBusy={setBusy}
                />
              ) : (
                <section className="plan-empty">
                  <BookOpen size={30} aria-hidden="true" />
                  <h2>选择计划开始查看</h2>
                  <p>
                    从上方选择计划查看正文与设计，也可新建计划或从“设置与工具”导入
                    Markdown。
                  </p>
                  <Button
                    variant="default"

                    disabled={busy}
                    onClick={() => select(null)}
                  >
                    新建计划
                  </Button>
                </section>
              )}
            </div>
          )}
          {view === "relations" && (
            <Relations
              session={current.session}
              onBusy={setBusy}
              onDirty={setDirty}
              guard={guard}
            />
          )}
          {view === "maintenance" && (
            <Maintenance
              session={current.session}
              projectId={current.project.project_id}
              onBusy={setBusy}
              onImported={saved}
            />
          )}
          {view === "events" && <Events session={current.session} />}
          {view === "activity" && (
            <Suspense fallback={<p role="status">正在加载 Agent 活动…</p>}>
              <AgentActivity key={current.session} session={current.session} />
            </Suspense>
          )}
          {view === "graph" && (
            <Suspense
              fallback={
                <section className="plan-section" role="status">
                  正在加载结构图…
                </section>
              }
            >
              <GraphView
                key={current.session}
                session={current.session}
                onOpen={select}
                onBusy={setBusy}
                onDirty={setDirty}
                guard={guard}
              />
            </Suspense>
          )}
        </>
      )}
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
              {busy ? "正在处理当前操作" : "放弃未保存的修改？"}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {busy
                ? "请等待操作完成后再切换。"
                : "当前编辑内容尚未形成修订。继续操作会丢弃这些修改。"}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>继续编辑</AlertDialogCancel>
            <AlertDialogAction
              disabled={busy}
              onClick={(event) => {
                event.preventDefault();
                const action = pending;
                setPending(null);
                setDirty(false);
                if (blocker.state === "blocked") blocker.proceed();
                else action?.();
              }}
            >
              放弃修改并继续
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
