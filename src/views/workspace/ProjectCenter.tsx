import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useEffect, useState } from "react";
import { toast } from "sonner";
import { Link, useSearchParams } from "react-router";
import { invoke } from "@tauri-apps/api/core";
import {
  Plus,
  FolderOpen,
  RefreshCw,
  FolderGit2,
  Settings2,
  Archive,
  ArchiveRestore,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Badge } from "@/components/ui/badge";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogFooter,
} from "@/components/ui/dialog";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { service, type RegisteredProject } from "@/lib/desktop-api";
import { errorText } from "@/lib/plan-api";
import { FormSelect, Choice, InfoHoverCard, SearchCombobox } from "./controls";
import { Hint, IconAction } from "./feedback";
import PathInput from "./PathInput";
import TablePager from "./TablePager";
import { useTableLayout } from "./TableLayout";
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

export default function ProjectCenter({
  projects,
  error,
  refresh,
  onCreated,
}: {
  projects: RegisteredProject[];
  error: string;
  refresh: () => void;
  onCreated: (key: string) => void;
}) {
  const w = useWorkspaceI18n();
  const layout = useTableLayout("desktop", "projects", [
    { id: "name", label: w("项目"), width: 320 },
    { id: "state", label: w("状态"), width: 112 },
    { id: "location", label: w("位置"), width: 144 },
    { id: "actions", label: w("操作"), width: 168 },
  ]);
  const [params, setParams] = useSearchParams();
  const [dialog, setDialog] = useState<
    "create" | "register" | "repository" | null
  >(null);
  const [repository, setRepository] = useState("");
  const [vault, setVault] = useState("");
  const [name, setName] = useState("");
  const [projectId, setProjectId] = useState("");
  const [available, setAvailable] = useState<
    { project_id: string; name: string }[]
  >([]);
  const setFailure = (value: string) => {
    if (value) toast.error(value);
  };
  const [busy, setBusy] = useState(false);
  const [archiveTarget, setArchiveTarget] = useState<RegisteredProject | null>(
    null
  );
  const [manageTarget, setManageTarget] = useState<RegisteredProject | null>(
    null
  );
  const [manageName, setManageName] = useState("");
  const [unregister, setUnregister] = useState(false);
  useEffect(() => {
    void invoke<string>("workspace_default_vault")
      .then((value) => setVault((previous) => previous || value))
      .catch(() => {});
  }, []);
  const [reading, setReading] = useState(false);
  const [reload, setReload] = useState(0);
  useEffect(() => {
    if (dialog !== "register" || !vault.trim()) {
      setReading(false);
      setAvailable([]);
      setProjectId("");
      return;
    }
    let live = true;
    setAvailable([]);
    setProjectId("");
    setReading(true);
    const timer = setTimeout(() => {
      void service<{ project_id: string; name: string }[]>("vault_projects", {
        vault: vault.trim(),
      })
        .then((items) => {
          if (live) {
            setAvailable(items);
            setProjectId(items[0]?.project_id ?? "");
          }
        })
        .catch((error) => {
          if (live) toast.error(errorText(error));
        })
        .finally(() => {
          if (live) setReading(false);
        });
    }, 250);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [dialog, vault, reload]);
  const q = params.get("q") ?? "";
  const lifecycle = params.get("lifecycle") ?? "active";
  const matches = projects.filter(
    (project) =>
      (lifecycle === "all" ||
        project.archived === (lifecycle === "archived")) &&
      `${project.name} ${project.project_id}`
        .toLowerCase()
        .includes(q.toLowerCase())
  );
  const page = Math.max(
    1,
    Math.min(
      Math.ceil(matches.length / 20) || 1,
      Number(params.get("page")) || 1
    )
  );
  function filter(key: string, value: string) {
    const next = new URLSearchParams(params);
    next.set(key, value);
    next.delete("page");
    setParams(next, { replace: true });
  }
  async function submit() {
    if (busy || (dialog === "register" && (reading || !projectId))) return;
    setBusy(true);
    setFailure("");
    try {
      const project =
        dialog === "repository"
          ? await service<RegisteredProject>("register_repository", {
              repository: repository.trim(),
            })
          : await service<RegisteredProject>(
              dialog === "create" ? "create_project" : "register_project",
              {
                vault: vault.trim(),
                project_id:
                  dialog === "create"
                    ? `project-${crypto.randomUUID()}`
                    : projectId.trim(),
                ...(dialog === "create"
                  ? { name: name.trim(), allow_cloud: false }
                  : {}),
              }
            );
      setDialog(null);
      toast.success(dialog === "create" ? w("项目已创建") : w("项目已注册"));
      onCreated(project.project_key);
    } catch (error) {
      setFailure(errorText(error));
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="grid gap-4">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h1 className="text-xl font-semibold">{w("项目中心")}</h1>
          <p className="text-muted-foreground text-sm">
            {w("管理项目资料、执行计划与 Agent 协作。")}
          </p>
        </div>
        <div className="flex shrink-0 gap-1">
          <IconAction
            label={w("从仓库绑定打开")}
            onClick={() => {
              setFailure("");
              setDialog("repository");
            }}
          >
            <FolderGit2 />
          </IconAction>
          <IconAction
            label={w("注册已有项目")}
            onClick={() => {
              setFailure("");
              setDialog("register");
            }}
          >
            <FolderOpen />
          </IconAction>
          <Button
            size="sm"
            onClick={() => {
              setFailure("");
              setDialog("create");
            }}
          >
            <Plus />
            {w("新建项目")}
          </Button>
        </div>
      </header>
      <div className="plan-table-toolbar">
        <Input
          className="h-8 max-w-64 min-w-20 flex-1"
          placeholder={w("搜索名称或项目 ID")}
          aria-label={w("搜索项目")}
          value={q}
          onChange={(event) => filter("q", event.target.value)}
        />
        <FormSelect
          value={lifecycle}
          aria-label={w("项目状态")}
          onValueChange={(value) => filter("lifecycle", value)}
        >
          <Choice value="active">{w("活动项目")}</Choice>
          <Choice value="archived">{w("已归档")}</Choice>
          <Choice value="all">{w("全部项目")}</Choice>
        </FormSelect>
        <IconAction label={w("刷新项目")} onClick={refresh}>
          <RefreshCw className="size-4" />
        </IconAction>
        {layout.controls}
        {error && (
          <Hint error>
            {error}
            {w("。请打开服务控制检查连接。")}
          </Hint>
        )}
        <TablePager
          jump={{
            current: page,
            total: Math.ceil(matches.length / 20),
            onJump: (page) => {
              const next = new URLSearchParams(params);
              next.set("page", String(page));
              setParams(next);
            },
          }}
          label={`${page}/${Math.max(1, Math.ceil(matches.length / 20))}`}
          previousDisabled={page <= 1}
          nextDisabled={page * 20 >= matches.length}
          previous={() => {
            const next = new URLSearchParams(params);
            next.set("page", String(page - 1));
            setParams(next);
          }}
          next={() => {
            const next = new URLSearchParams(params);
            next.set("page", String(page + 1));
            setParams(next);
          }}
        />
      </div>
      <Table
        style={layout.style}
        className="[&_td]:break-words [&_td]:whitespace-normal"
      >
        {layout.colgroup}
        <TableHeader>
          <TableRow>
            <TableHead>{w("项目")}</TableHead>
            <TableHead>{w("状态")}</TableHead>
            <TableHead>{w("位置")}</TableHead>
            <TableHead className="w-24" />
          </TableRow>
        </TableHeader>
        <TableBody>
          {matches.slice((page - 1) * 20, page * 20).map((project) => (
            <TableRow key={project.project_key}>
              <TableCell>
                <Button asChild variant="link" className="h-auto px-0">
                  <Link to={`/projects/${project.project_key}/overview`}>
                    {project.name}
                  </Link>
                </Button>
                <p className="text-muted-foreground text-xs">
                  {project.project_id}
                </p>
              </TableCell>
              <TableCell>
                <Badge variant="outline">
                  {project.archived ? w("已归档") : w("活动")}
                </Badge>
              </TableCell>
              <TableCell>
                <InfoHoverCard
                  trigger={
                    <Button size="sm" variant="ghost">
                      {w("知识库位置")}
                    </Button>
                  }
                >
                  <p className="break-all">{project.vault}</p>
                  <p className="mt-1 text-xs break-all">
                    Vault {project.vault_id}
                  </p>
                </InfoHoverCard>
              </TableCell>
              <TableCell>
                <IconAction
                  label={w("管理项目")}
                  disabled={busy}
                  onClick={() => {
                    setManageTarget(project);
                    setManageName(project.name);
                    setUnregister(false);
                  }}
                >
                  <Settings2 />
                </IconAction>
                <IconAction
                  label={project.archived ? w("恢复项目") : w("归档项目")}
                  disabled={busy}
                  onClick={() => setArchiveTarget(project)}
                >
                  {project.archived ? <ArchiveRestore /> : <Archive />}
                </IconAction>
              </TableCell>
            </TableRow>
          ))}
          {!matches.length && (
            <TableRow>
              <TableCell
                colSpan={4}
                className="text-muted-foreground h-40 text-center"
              >
                {error ? w("连接服务后查看项目") : w("暂无匹配的项目")}
              </TableCell>
            </TableRow>
          )}
        </TableBody>
      </Table>
      <Dialog
        open={dialog !== null}
        onOpenChange={(open) => {
          if (!busy && !open) setDialog(null);
        }}
      >
        <DialogContent
          className="max-h-[calc(100dvh-2rem)] overflow-hidden"
          showCloseButton={!busy}
          onEscapeKeyDown={(event) => {
            if (busy) event.preventDefault();
          }}
          onInteractOutside={(event) => {
            if (busy) event.preventDefault();
          }}
        >
          <DialogHeader>
            <DialogTitle>
              {dialog === "create"
                ? w("新建项目")
                : dialog === "repository"
                  ? w("从仓库绑定打开")
                  : w("注册已有项目")}
            </DialogTitle>
            <DialogDescription>
              {w("项目保存在选定知识库中，通过服务统一访问。")}
            </DialogDescription>
          </DialogHeader>
          <form
            id="project-entry"
            className="grid gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              void submit();
            }}
          >
            {dialog === "repository" ? (
              <Label className="grid gap-2">
                {w("Git 仓库根目录")}
                <PathInput
                  value={repository}
                  required
                  disabled={busy}
                  onValueChange={setRepository}
                />
              </Label>
            ) : (
              <>
                <Label className="grid gap-2">
                  {w("知识库目录")}
                  <PathInput
                    value={vault}
                    required
                    disabled={busy}
                    onValueChange={(value) => {
                      setVault(value);
                      setAvailable([]);
                    }}
                  />
                </Label>
                {dialog === "create" ? (
                  <Label className="grid gap-2">
                    {w("项目名称")}
                    <Input
                      autoFocus
                      value={name}
                      required
                      maxLength={200}
                      disabled={busy}
                      onChange={(event) => setName(event.target.value)}
                    />
                  </Label>
                ) : (
                  <>
                    <Label className="grid gap-2">
                      {w("已有项目")}
                      <div className="flex min-w-0 items-center gap-1">
                        <SearchCombobox
                          label={w("已有项目")}
                          value={projectId}
                          onValueChange={setProjectId}
                          disabled={busy || reading}
                          placeholder={
                            reading ? w("正在读取项目…") : w("选择项目")
                          }
                          emptyText={w("此目录没有项目")}
                          className="w-full"
                          groups={[
                            {
                              label: w("当前知识库"),
                              items: available.map((project) => ({
                                value: project.project_id,
                                label: `${project.name} · ${project.project_id}`,
                              })),
                            },
                          ]}
                        />
                        <IconAction
                          label={w("重新读取项目")}
                          disabled={busy || reading || !vault.trim()}
                          onClick={() => setReload((value) => value + 1)}
                        >
                          <RefreshCw />
                        </IconAction>
                      </div>
                    </Label>
                  </>
                )}
              </>
            )}
          </form>
          <DialogFooter>
            <Button
              variant="outline"
              disabled={busy}
              onClick={() => setDialog(null)}
            >
              {w("取消")}
            </Button>
            <Button
              type="submit"
              form="project-entry"
              disabled={
                busy || (dialog === "register" && (reading || !projectId))
              }
            >
              {busy
                ? w("处理中…")
                : dialog === "create"
                  ? w("创建并打开")
                  : w("注册并打开")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <Dialog
        open={!!manageTarget}
        onOpenChange={(open) => {
          if (!open && !busy) setManageTarget(null);
        }}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>{w("管理项目")}</DialogTitle>
            <DialogDescription>
              {w("改名保留项目身份；移除注册保留磁盘资料，并撤销该项目连接。")}
            </DialogDescription>
          </DialogHeader>
          <Label className="grid gap-2">
            {w("项目名称")}
            <Input
              value={manageName}
              disabled={busy}
              onChange={(e) => setManageName(e.target.value)}
            />
          </Label>
          <DialogFooter>
            <Button
              variant="outline"
              disabled={busy}
              onClick={() => setUnregister(true)}
            >
              {w("移除注册…")}
            </Button>
            <Button
              disabled={busy || !manageName.trim()}
              onClick={() => {
                if (!manageTarget || busy) return;
                setBusy(true);
                void service<{ project_sequence: number }>("project", {
                  project_key: manageTarget.project_key,
                  command: { method: "read", command: { method: "bootstrap" } },
                })
                  .then((current) =>
                    service("rename_project", {
                      project_key: manageTarget.project_key,
                      name: manageName.trim(),
                      expected_sequence: current.project_sequence,
                    })
                  )
                  .then(() => {
                    setManageTarget(null);
                    refresh();
                    toast.success(w("项目名称已保存"));
                  })
                  .catch((e) => setFailure(errorText(e)))
                  .finally(() => setBusy(false));
              }}
            >
              {w("保存名称")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <AlertDialog
        open={unregister}
        onOpenChange={(open) => {
          if (!busy) setUnregister(open);
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{w("移除该项目注册？")}</AlertDialogTitle>
            <AlertDialogDescription>
              {w(
                "项目正文、历史和本机草稿保留。Agent 连接权限会撤销，未开始作业无法继续；之后可重新注册。"
              )}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={busy}>{w("取消")}</AlertDialogCancel>
            <AlertDialogAction
              disabled={busy}
              onClick={(event) => {
                event.preventDefault();
                if (!manageTarget || busy) return;
                setBusy(true);
                void service("unregister_project", {
                  project_key: manageTarget.project_key,
                })
                  .then(() => {
                    setUnregister(false);
                    setManageTarget(null);
                    refresh();
                    toast.success(w("已移除项目注册"));
                  })
                  .catch((e) => setFailure(errorText(e)))
                  .finally(() => setBusy(false));
              }}
            >
              {w("移除注册")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
      <AlertDialog
        open={archiveTarget !== null}
        onOpenChange={(open) => {
          if (!open && !busy) setArchiveTarget(null);
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {archiveTarget?.archived ? w("恢复项目？") : w("归档项目？")}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {archiveTarget?.archived
                ? w("恢复后可继续写入项目；既有 Agent 权限仍以服务记录为准。")
                : w(
                    "归档后停止接受该项目的写入。历史资料保留，之后可以恢复项目。"
                  )}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={busy}>{w("取消")}</AlertDialogCancel>
            <AlertDialogAction
              disabled={busy}
              onClick={(event) => {
                event.preventDefault();
                if (!archiveTarget || busy) return;
                setBusy(true);
                setFailure("");
                void service("archive_project", {
                  project_key: archiveTarget.project_key,
                  archived: !archiveTarget.archived,
                })
                  .then(() => {
                    setArchiveTarget(null);
                    refresh();
                  })
                  .catch((e) => {
                    setFailure(errorText(e));
                    setArchiveTarget(null);
                  })
                  .finally(() => setBusy(false));
              }}
            >
              {busy ? w("处理中…") : w("确认")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
