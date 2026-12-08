import { formatWorkspaceDate } from "@/lib/workspace-i18n";
import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useCallback, useEffect, useRef, useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { Button } from "@/components/ui/button";
import PathInput from "./PathInput";
import { Hint, IconAction } from "./feedback";
import { RefreshCw } from "lucide-react";
import { useTableLayout } from "./TableLayout";
import TablePager from "./TablePager";
import { usePageQuery } from "./usePageQuery";
import { toast } from "sonner";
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
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { projectCommand, service } from "@/lib/desktop-api";
import { errorText } from "@/lib/plan-api";
import { Choice, DetailDialog, FormCheckbox, FormSelect } from "./controls";
import ProposalDiff from "./ProposalDiff";
import { readState, stateKey, writeState } from "@/lib/route-state";

interface ImportRow {
  document_id: string;
  title: string;
  source: string;
  current_revision: number;
  state: string;
  resolution: string;
  before?: string;
  after?: string;
}
interface Job {
  job_id: string;
  hash: string;
  state: string;
  created_at: number;
  spec: {
    kind: string;
    output?: string;
    snapshot?: string;
    manifest?: string;
    choices?: Record<string, string>;
  };
  baseline: {
    projects: [string, number][];
    import?: {
      rows: ImportRow[];
      batch_count: number;
      unresolved: boolean;
      validated: boolean;
      changes: { op: string; change: Record<string, unknown> }[];
    };
  };
  receipt: unknown;
  error?: { message: string };
}
const getKinds = (): Record<string, string> => ({
  audit: w("完整性检查"),
  index: w("处理索引"),
  rebuild: w("重建检索索引"),
  backup: w("创建备份"),
  restore: w("恢复到新目录"),
  migrate: w("迁移并升级知识库"),
  import: w("按清单导入项目资料"),
});
const getStates = (): Record<string, string> => ({
  prepared: w("待审阅"),
  queued: w("排队中"),
  running: w("处理中"),
  paused: w("已暂停"),
  interrupted: w("已中断"),
  succeeded: w("已完成"),
  failed: w("失败"),
  cancelled: w("已取消"),
});
export default function MaintenancePage({
  projectKey,
  onBusy,
}: {
  projectKey: string;
  onBusy: (value: boolean) => void;
}) {
  const w = useWorkspaceI18n();
  const { jobId, rowId } = useParams();
  const navigate = useNavigate();
  const generation = useRef(0);
  const requestId = useRef(0);
  const writing = useRef(false);
  const nextRoute = useRef<string | null>(null);
  const base = `/projects/${projectKey}/settings/storage`;
  const [jobs, setJobs] = useState<Job[]>([]);
  const [page, setPage] = usePageQuery();
  const currentPage = Math.min(
    page,
    Math.max(0, Math.ceil(jobs.length / 20) - 1)
  );
  const layout = useTableLayout(projectKey, "maintenance-jobs", [
    { id: "job", label: w("作业"), width: 240 },
    { id: "state", label: w("状态"), width: 100 },
    { id: "time", label: w("创建时间"), width: 200 },
  ]);
  const [job, setJob] = useState<Job | null>(null);
  const [kind, setKind] = useState("audit");
  const [output, setOutput] = useState("");
  const [snapshot, setSnapshot] = useState("");
  const [manifest, setManifest] = useState("");
  const [row, setRow] = useState<ImportRow | null>(null);
  const [choices, setChoices] = useState<Record<string, string>>({});
  const [repository, setRepository] = useState("");
  const [replace, setReplace] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const setNotice = (value: string) => {
    if (value) toast.success(value);
  };
  const restoredChoices = useRef("");
  useEffect(() => {
    if (!job) return;
    const identity = `${projectKey}:${job.hash}`;
    if (restoredChoices.current === identity) return;
    restoredChoices.current = identity;
    const restored = readState<Record<string, string>>(
      localStorage,
      stateKey(projectKey, "import-choices", job.hash),
      {},
      (value): value is Record<string, string> =>
        !!value &&
        typeof value === "object" &&
        !Array.isArray(value) &&
        Object.values(value).every(
          (item) => item === "source" || item === "keep"
        )
    );
    const ids = new Set(
      job.baseline.import?.rows.map((row) => row.document_id)
    );
    setChoices(
      Object.fromEntries(Object.entries(restored).filter(([id]) => ids.has(id)))
    );
  }, [projectKey, job]);
  const refresh = useCallback(async () => {
    const epoch = generation.current;
    const sequence = ++requestId.current;
    try {
      if (jobId) {
        const value = await service<Job>("maintenance", {
          action: "get",
          project_key: projectKey,
          job_id: jobId,
        });
        if (epoch === generation.current && sequence === requestId.current)
          setJob(value);
      } else {
        const value = await service<Job[]>("maintenance", {
          action: "list",
          project_key: projectKey,
        });
        if (epoch === generation.current && sequence === requestId.current)
          setJobs(value);
      }
    } catch (e) {
      if (epoch === generation.current && sequence === requestId.current)
        setError(errorText(e));
    }
  }, [projectKey, jobId]);
  useEffect(() => {
    const epoch = ++generation.current;
    restoredChoices.current = "";
    setJob(null);
    setJobs([]);
    setChoices({});
    setError("");
    setNotice("");
    void refresh();
    const timer = setInterval(() => void refresh(), 2000);
    return () => {
      generation.current = epoch + 1;
      clearInterval(timer);
    };
  }, [refresh]);
  useEffect(() => {
    let live = true;
    setRow(null);
    if (rowId !== undefined && jobId)
      void service<ImportRow>("maintenance", {
        action: "import_document",
        project_key: projectKey,
        job_id: jobId,
        index: Number(rowId),
      })
        .then((value) => {
          if (live) setRow(value);
        })
        .catch((e) => {
          if (live) setError(errorText(e));
        });
    return () => {
      live = false;
    };
  }, [projectKey, jobId, rowId]);
  async function act(operation: () => Promise<void>) {
    if (writing.current) return;
    writing.current = true;
    const epoch = generation.current;
    setBusy(true);
    onBusy(true);
    setError("");
    try {
      await operation();
    } catch (e) {
      if (epoch === generation.current) toast.error(errorText(e));
    } finally {
      writing.current = false;
      onBusy(false);
      if (epoch === generation.current) {
        setBusy(false);
        if (nextRoute.current) navigate(nextRoute.current);
      }
      nextRoute.current = null;
    }
  }
  return (
    <section className="plan-section">
      <header className="flex items-center justify-between gap-2">
        <div className="plan-title">
          <h1 className="text-xl font-semibold">
            {jobId ? w("维护作业") : w("存储与维护")}
          </h1>
          <Hint>
            {w(
              "作业和结果由后台服务保存。退出桌面不取消作业；服务重启后，中断的工作需要明确续作。"
            )}
          </Hint>
          {error && <Hint error>{error}</Hint>}
        </div>
        {jobId && (
          <Button asChild variant="link">
            <Link to={base}>{w("全部作业")}</Link>
          </Button>
        )}
      </header>
      {!jobId && (
        <div className="flex flex-wrap items-center gap-2">
          {!jobId && (
            <DetailDialog
              title={w("仓库绑定")}
              description={w(
                "在仓库中保存指向当前项目的关联文件。仓库需已忽略 .agent 目录。"
              )}
              busy={busy}
              footer={
                <Button
                  disabled={busy || !repository.trim()}
                  onClick={() =>
                    void act(async () => {
                      await projectCommand(projectKey, "bind", {
                        repository: repository.trim(),
                        replace_existing: replace,
                      });
                      setReplace(false);
                      setError("");
                      setNotice(w("仓库绑定已保存。"));
                    })
                  }
                >
                  {w("保存绑定")}
                </Button>
              }
            >
              {error && <Hint error>{error}</Hint>}
              <Label className="grid gap-2">
                {w("仓库根目录")}
                <PathInput
                  value={repository}
                  onValueChange={(value) => {
                    setRepository(value);
                    setReplace(false);
                  }}
                />
              </Label>
              <Label className="flex gap-2">
                <FormCheckbox
                  checked={replace}
                  onCheckedChange={(checked) => setReplace(checked === true)}
                />
                {w("确认替换已有的不同绑定")}
              </Label>
            </DetailDialog>
          )}
          {!jobId && (
            <DetailDialog
              title={w("准备维护作业")}
              description={w(
                "选择操作后先生成固定计划。预览本身不执行备份、迁移或索引。"
              )}
              busy={busy}
              footer={
                <Button
                  disabled={busy}
                  onClick={() =>
                    void act(async () => {
                      const result = await service<Job>("maintenance", {
                        action: "prepare",
                        project_key: projectKey,
                        spec: {
                          kind,
                          ...(["backup", "restore", "migrate"].includes(kind)
                            ? { output }
                            : {}),
                          ...(kind === "restore" ? { snapshot } : {}),
                          ...(kind === "import" ? { manifest } : {}),
                          ...(kind === "index"
                            ? { max_documents: 16, retry_failed: true }
                            : {}),
                        },
                      });
                      setJobs((old) => [result, ...old]);
                      nextRoute.current = `${base}/jobs/${result.job_id}`;
                    })
                  }
                >
                  {w("生成预览")}
                </Button>
              }
            >
              {error && <Hint error>{error}</Hint>}
              <Label className="grid gap-2">
                {w("维护操作")}
                <FormSelect value={kind} onValueChange={setKind}>
                  {Object.entries(getKinds()).map(([id, label]) => (
                    <Choice key={id} value={id}>
                      {label}
                    </Choice>
                  ))}
                </FormSelect>
              </Label>
              {["backup", "restore", "migrate"].includes(kind) && (
                <Label className="grid gap-2">
                  {w("新的目标目录")}
                  <PathInput
                    mode="new-directory"
                    value={output}
                    onValueChange={setOutput}
                    placeholder={w("尚不存在的绝对路径")}
                  />
                </Label>
              )}
              {kind === "restore" && (
                <Label className="grid gap-2">
                  {w("备份目录")}
                  <PathInput value={snapshot} onValueChange={setSnapshot} />
                </Label>
              )}
              {kind === "import" && (
                <Label className="grid gap-2">
                  {w("导入清单路径")}
                  <PathInput
                    mode="file"
                    value={manifest}
                    onValueChange={setManifest}
                    placeholder={w("包含资料、任务与关系映射的 JSON 清单")}
                  />
                </Label>
              )}
              {kind === "index" && (
                <p className="text-sm">
                  {w("每次最多处理 16 份资料；可重复准备下一批。")}
                </p>
              )}
            </DetailDialog>
          )}
        </div>
      )}
      {rowId !== undefined && (
        <section className="grid gap-2">
          <Button asChild variant="link" className="w-fit">
            <Link to={`${base}/jobs/${jobId}`}>{w("返回导入预览")}</Link>
          </Button>
          {row ? (
            <>
              <h2>
                {row.title} · {row.document_id}
              </h2>
              <ProposalDiff
                before={row.before ?? ""}
                after={row.after ?? ""}
                disabled={false}
              />
            </>
          ) : (
            <p role="status">{w("正在读取固定差异…")}</p>
          )}
        </section>
      )}
      {jobId
        ? job && (
            <>
              <div className="rounded-md border p-3">
                <h2 className="font-medium">
                  {getKinds()[job.spec.kind] ?? job.spec.kind} ·{" "}
                  {getStates()[job.state] ?? job.state}
                </h2>
                <p className="text-muted-foreground text-sm break-all">
                  {w("作业")}
                  {job.job_id}
                </p>
                {job.error && <Hint error>{job.error.message}</Hint>}
              </div>
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>{w("项目")}</TableHead>
                    <TableHead>{w("预览时序列")}</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {job.baseline.projects.map(([id, sequence]) => (
                    <TableRow key={id}>
                      <TableCell>{id}</TableCell>
                      <TableCell>{sequence}</TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
              {job.spec.output && (
                <p className="text-sm break-all">
                  {w("目标目录：")}
                  {job.spec.output}
                </p>
              )}
              {job.spec.snapshot && (
                <p className="text-sm break-all">
                  {w("备份来源：")}
                  {job.spec.snapshot}
                </p>
              )}
              {job.spec.kind === "migrate" && (
                <p className="text-sm">
                  {w(
                    "复制同一知识库的全部项目，校验后切换注册位置。原目录保留，资料 ID 和引用不变。预览后来源有变化时会拒绝切换。"
                  )}
                </p>
              )}
              {job.baseline.import && (
                <>
                  <p className="text-sm">
                    {job.baseline.import.rows.length} {w("份资料 ·")}{" "}
                    {job.baseline.import.batch_count}{" "}
                    {w(
                      "批，分批生效。已完成的批次保留；中断后从回执检查点续作。"
                    )}
                  </p>
                  <p className="text-muted-foreground text-xs">
                    {job.baseline.import.validated
                      ? w("全部资料、关系和任务已在隔离副本中预检通过。")
                      : w("解决冲突后重新生成预览，才能执行完整预检。")}
                  </p>
                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead>{w("资料")}</TableHead>
                        <TableHead>{w("变化")}</TableHead>
                        <TableHead>{w("处理方式")}</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {job.baseline.import.rows.map((item, index) => (
                        <TableRow key={item.document_id}>
                          <TableCell>
                            <Button
                              asChild
                              variant="link"
                              className="h-auto p-0"
                            >
                              <Link
                                to={`${base}/jobs/${jobId}/documents/${index}`}
                              >
                                {item.title}
                              </Link>
                            </Button>
                          </TableCell>
                          <TableCell>
                            {{
                              new: w("新增"),
                              same: w("已一致"),
                              source_changed: w("来源变化"),
                              library_changed: w("库内变化"),
                              conflict: w("双方变化"),
                            }[item.state] ?? item.state}
                          </TableCell>
                          <TableCell>
                            <FormSelect
                              aria-label={w("{0}处理方式", [item.title])}
                              value={
                                choices[item.document_id] ?? item.resolution
                              }
                              disabled={busy || job.state !== "prepared"}
                              onValueChange={(value) => {
                                const next = {
                                  ...choices,
                                  [item.document_id]: value,
                                };
                                setChoices(next);
                                writeState(
                                  localStorage,
                                  stateKey(
                                    projectKey,
                                    "import-choices",
                                    job.hash
                                  ),
                                  next
                                );
                              }}
                            >
                              <Choice value="unresolved">
                                {w("需要选择")}
                              </Choice>
                              <Choice value="keep">{w("保留库内")}</Choice>
                              <Choice value="source">{w("采用来源")}</Choice>
                            </FormSelect>
                          </TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                  {!!job.baseline.import.changes?.length && (
                    <Table>
                      <TableHeader>
                        <TableRow>
                          <TableHead>{w("对象")}</TableHead>
                          <TableHead>{w("修订")}</TableHead>
                          <TableHead>{w("变更")}</TableHead>
                        </TableRow>
                      </TableHeader>
                      <TableBody>
                        {job.baseline.import.changes.map((item, index) => (
                          <TableRow key={index}>
                            <TableCell>
                              {String(
                                item.change.task_id ?? item.change.relation_id
                              )}
                            </TableCell>
                            <TableCell>
                              r{String(item.change.expected_revision)} → r
                              {Number(item.change.expected_revision) + 1}
                            </TableCell>
                            <TableCell>
                              {item.op === "relation"
                                ? `${item.change.source_id} → ${item.change.target_id} · ${item.change.kind} · ${item.change.active ? w("启用") : w("停用")}`
                                : w("任务 · {0}", [item.change.status])}
                            </TableCell>
                          </TableRow>
                        ))}
                      </TableBody>
                    </Table>
                  )}
                  <Button
                    variant="outline"
                    disabled={busy || !Object.keys(choices).length}
                    onClick={() =>
                      void act(async () => {
                        const next = await service<Job>("maintenance", {
                          action: "prepare",
                          project_key: projectKey,
                          spec: {
                            ...job.spec,
                            choices: { ...job.spec.choices, ...choices },
                          },
                        });
                        setJobs((old) => [next, ...old]);
                        setChoices({});
                        nextRoute.current = `${base}/jobs/${next.job_id}`;
                      })
                    }
                  >
                    {w("按所选处理方式生成新预览")}
                  </Button>
                </>
              )}
              <div className="flex gap-2">
                <Button
                  disabled={
                    busy ||
                    !!job.baseline.import?.unresolved ||
                    Object.keys(choices).length > 0 ||
                    !["prepared", "paused", "interrupted", "failed"].includes(
                      job.state
                    )
                  }
                  onClick={() => setConfirm(true)}
                >
                  {job.state === "prepared"
                    ? w("审阅并执行")
                    : w("重试 / 续作")}
                </Button>
                <Button
                  variant="outline"
                  disabled={
                    busy ||
                    ["running", "succeeded", "cancelled"].includes(job.state)
                  }
                  onClick={() =>
                    void act(async () => {
                      await service("maintenance", {
                        action: "cancel",
                        project_key: projectKey,
                        job_id: job.job_id,
                      });
                      await refresh();
                    })
                  }
                >
                  {w("取消后续工作")}
                </Button>
              </div>
              {job.receipt != null && (
                <pre className="overflow-auto rounded-md border p-3 text-xs break-all whitespace-pre-wrap">
                  {JSON.stringify(job.receipt, null, 2)}
                </pre>
              )}
              <p className="text-muted-foreground text-xs break-all">
                {w("计划摘要：")}
                {job.hash}
              </p>
            </>
          )
        : !jobId && (
            <>
              <div className="plan-table-toolbar">
                <span className="text-muted-foreground mr-auto text-xs">
                  {jobs.length} {w("项作业")}
                </span>
                <IconAction
                  label={w("刷新作业")}
                  onClick={() => void refresh()}
                >
                  <RefreshCw />
                </IconAction>
                {layout.controls}
                <TablePager
                  jump={{
                    current: currentPage + 1,
                    total: Math.ceil(jobs.length / 20),
                    onJump: (page) => setPage(page - 1),
                  }}
                  previous={() => setPage(Math.max(0, currentPage - 1))}
                  next={() => setPage(currentPage + 1)}
                  previousDisabled={currentPage === 0}
                  nextDisabled={(currentPage + 1) * 20 >= jobs.length}
                />
              </div>
              <Table style={layout.style}>
                {layout.colgroup}
                <TableHeader>
                  <TableRow>
                    <TableHead>{w("作业")}</TableHead>
                    <TableHead>{w("状态")}</TableHead>
                    <TableHead>{w("创建时间")}</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {jobs
                    .slice(currentPage * 20, (currentPage + 1) * 20)
                    .map((item) => (
                      <TableRow key={item.job_id}>
                        <TableCell>
                          <Button asChild variant="link" className="h-auto p-0">
                            <Link to={`${base}/jobs/${item.job_id}`}>
                              {getKinds()[item.spec.kind] ?? item.spec.kind}
                            </Link>
                          </Button>
                        </TableCell>
                        <TableCell>
                          {getStates()[item.state] ?? item.state}
                        </TableCell>
                        <TableCell>
                          {formatWorkspaceDate(item.created_at * 1000)}
                        </TableCell>
                      </TableRow>
                    ))}
                  {!jobs.length && (
                    <TableRow>
                      <TableCell
                        colSpan={3}
                        className="text-muted-foreground h-24 text-center"
                      >
                        {w("暂无维护作业")}
                      </TableCell>
                    </TableRow>
                  )}
                </TableBody>
              </Table>
            </>
          )}
      <AlertDialog
        open={confirm}
        onOpenChange={(value) => {
          if (!busy) setConfirm(value);
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{w("执行已审阅的维护计划？")}</AlertDialogTitle>
            <AlertDialogDescription>
              {w(
                "仅执行当前摘要对应的计划。来源或权限变化可能使计划失效；迁移后以新位置为准，旧目录保留。"
              )}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={busy}>
              {w("返回检查")}
            </AlertDialogCancel>
            <AlertDialogAction
              disabled={busy}
              onClick={(e) => {
                e.preventDefault();
                if (job)
                  void act(async () => {
                    await service("maintenance", {
                      action: "start",
                      project_key: projectKey,
                      job_id: job.job_id,
                      hash: job.hash,
                    });
                    setConfirm(false);
                    await refresh();
                  });
              }}
            >
              {busy ? w("提交中…") : w("确认执行")}
            </AlertDialogAction>
          </AlertDialogFooter>
          {error && <Hint error>{error}</Hint>}
        </AlertDialogContent>
      </AlertDialog>
    </section>
  );
}
