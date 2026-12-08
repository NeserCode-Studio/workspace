import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { FormInput as Input } from "./controls";
import PathInput from "./PathInput";
import {
  FormFieldset,
  ActionDialog,
  InfoHoverCard,
  FormCheckbox,
  SearchCombobox,
} from "./controls";
import { Card } from "@/components/ui/card";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { DialogClose, DialogFooter } from "@/components/ui/dialog";
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  FolderOpen,
  Plus,
  RefreshCw,
  Settings2,
  GitBranch,
  HardDrive,
  Info,
  Pencil,
} from "lucide-react";
import { errorText, request, type Session } from "@/lib/plan-api";
import { entryError, entryValidation } from "@/lib/project-entry";
import {
  clearRecentProjects,
  projectKey,
  readRecentProjects,
  rememberProject,
  type ProjectLocation,
} from "@/lib/recent-projects";

function preference(key: string) {
  try {
    return localStorage.getItem(key) ?? "";
  } catch {
    return "";
  }
}

export default function ProjectGate({
  onOpen,
}: {
  onOpen: (value: Session) => void;
}) {
  const w = useWorkspaceI18n();
  const [vault, setVault] = useState(() => preference("plan-vault"));
  const [openId, setOpenId] = useState(() => preference("plan-project"));
  const [mode, setMode] = useState(() =>
    preference("plan-project") ? "open" : "create"
  );
  const [recent, setRecent] = useState(readRecentProjects);
  const [developmentProject, setDevelopmentProject] =
    useState<ProjectLocation | null>(null);
  const [discoveryError, setDiscoveryError] = useState("");
  const [createId, setCreateId] = useState(`project-${crypto.randomUUID()}`);
  const [defaultVault, setDefaultVault] = useState("");
  const [name, setName] = useState("");
  const [cloud, setCloud] = useState(false);
  const [repository, setRepository] = useState("");
  const [projects, setProjects] = useState<
    { project_id: string; name: string }[] | null
  >(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [pathError, setPathError] = useState("");
  const [defaultsLoading, setDefaultsLoading] = useState(true);
  const [custom, setCustom] = useState(false);
  const [settingsError, setSettingsError] = useState("");
  const [repositoryOpen, setRepositoryOpen] = useState(false);
  const [repositoryError, setRepositoryError] = useState("");
  const [manualOpen, setManualOpen] = useState(false);
  const active = useRef(false);
  const errorRef = useRef<HTMLParagraphElement>(null);
  const repositoryErrorRef = useRef<HTMLParagraphElement>(null);
  const settingsErrorRef = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    let live = true;
    void request<ProjectLocation | null>("development_project")
      .then((project) => {
        if (live) setDevelopmentProject(project);
      })
      .catch(() => {
        if (live)
          setDiscoveryError(
            w("本项目计划入口暂不可用，可通过“打开已有项目”填写知识库目录。")
          );
      });
    return () => {
      live = false;
    };
  }, [w]);
  useEffect(() => {
    if (error && !custom && !repositoryOpen) errorRef.current?.focus();
  }, [error, custom, repositoryOpen]);
  useEffect(() => {
    if (repositoryError) repositoryErrorRef.current?.focus();
  }, [repositoryError]);
  useEffect(() => {
    if (settingsError && custom) settingsErrorRef.current?.focus();
  }, [settingsError, custom]);
  useEffect(() => {
    let live = true;
    void invoke<string>("workspace_default_vault")
      .then((path) => {
        if (live) {
          setDefaultVault(path);
          setVault((previous) => previous || path);
        }
      })
      .catch((error) => {
        if (live) {
          setPathError(
            w("未能读取默认目录：{0}。请手动填写存储目录。", [errorText(error)])
          );
          setCustom(true);
        }
      })
      .finally(() => {
        if (live) setDefaultsLoading(false);
      });
    return () => {
      live = false;
    };
  }, [w]);
  async function act(
    operation: () => Promise<void>,
    target: "page" | "repository" = "page"
  ) {
    if (active.current) return;
    active.current = true;
    setBusy(true);
    const setFailure = target === "repository" ? setRepositoryError : setError;
    setFailure("");
    try {
      await operation();
    } catch (error) {
      setFailure(entryError(error, errorText));
    } finally {
      active.current = false;
      setBusy(false);
    }
  }
  function opened(value: Session, directory?: string) {
    if (directory) {
      setRecent(
        rememberProject({
          vault: directory,
          project_id: value.project.project_id,
          name: value.project.name,
          opened_at: Date.now(),
        })
      );
      try {
        localStorage.setItem("plan-vault", directory);
        localStorage.setItem("plan-project", value.project.project_id);
      } catch {
        /* Opening the project does not depend on remembering the last location. */
      }
    }
    onOpen(value);
  }
  async function open(create: boolean) {
    const projectId = (create ? createId : openId).trim();
    const directory = vault.trim();
    const invalid = entryValidation(
      directory,
      projectId,
      create ? name : undefined
    );
    if (invalid) {
      if (create && (directory === "" || !invalid.includes(w("名称")))) {
        setSettingsError(invalid);
        setCustom(true);
      } else {
        setError(invalid);
        if (!create && !projectId) setManualOpen(true);
      }
      return;
    }
    const value = await request<Session>(
      create ? "create" : "open",
      create
        ? {
            vault: directory,
            project_id: projectId,
            name: name.trim(),
            allow_cloud: cloud,
          }
        : { vault: directory, project_id: projectId }
    );
    opened(value, directory);
  }
  function changeVault(value: string) {
    setVault(value);
    setProjects(null);
    setError("");
  }
  const listed = (projects ?? []).map((project) => ({
    ...project,
    vault: vault.trim(),
  }));
  const suggested = developmentProject ? [developmentProject] : [];
  const choices = [...recent, ...suggested, ...listed];
  const historyKeys = new Set(
    recent.map((item) => projectKey(item.vault, item.project_id))
  );
  const knownKeys = new Set([
    ...historyKeys,
    ...suggested.map((item) => projectKey(item.vault, item.project_id)),
  ]);
  const projectItem = (item: {
    vault: string;
    project_id: string;
    name: string;
  }) => ({
    value: projectKey(item.vault, item.project_id),
    label: item.name,
    detail: `${item.project_id} · ${item.vault}`,
    keywords: [item.project_id, item.vault],
  });
  return (
    <section className="plan-gate">
      <header>
        <div className="plan-row">
          <FolderOpen aria-hidden="true" size={22} />
          <h1>{w("项目计划工作台")}</h1>
        </div>
        <p className="plan-muted">
          {w("计划与设计保存在本机知识库中，供 Agent 持续使用。")}
        </p>
      </header>
      {developmentProject && (
        <div className="plan-row">
          <Button
            variant="outline"
            size="sm"
            type="button"
            disabled={busy}
            onClick={() =>
              void act(async () => {
                const value = await request<Session>("open", {
                  vault: developmentProject.vault,
                  project_id: developmentProject.project_id,
                });
                opened(value, developmentProject.vault);
              })
            }
          >
            <FolderOpen aria-hidden="true" />
            {w("打开本项目计划")}
          </Button>
          <span className="plan-muted">{developmentProject.name}</span>
        </div>
      )}
      {discoveryError && <p className="plan-muted">{discoveryError}</p>}
      <Tabs
        value={mode}
        onValueChange={(value) => {
          if (!busy) {
            setMode(value);
            setError("");
          }
        }}
        className="gap-3"
      >
        <TabsList aria-label={w("项目入口")} className="w-full">
          <TabsTrigger disabled={busy} value="create">
            {w("新建项目")}
          </TabsTrigger>
          <TabsTrigger disabled={busy} value="open">
            {w("打开已有项目")}
          </TabsTrigger>
        </TabsList>
        {error && (
          <p ref={errorRef} tabIndex={-1} role="alert" className="plan-error">
            {error}
          </p>
        )}
        <Card
          className="plan-panel plan-form gap-0 py-0 shadow-none"
          aria-busy={busy}
        >
          <TabsContent value={mode} className="m-0">
            {mode === "create" ? (
              <form
                className="plan-form"
                aria-label={w("新建项目")}
                onSubmit={(event) => {
                  event.preventDefault();
                  void act(() => open(true));
                }}
              >
                <FormFieldset disabled={busy} className="plan-form">
                  <Label>
                    {w("项目名称")}
                    <Input
                      required
                      value={name}
                      maxLength={256}
                      onChange={(event) => setName(event.target.value)}
                      placeholder={w("例如：我的项目计划")}
                      autoComplete="off"
                    />
                  </Label>
                  <InfoHoverCard
                    trigger={
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        className="plan-entry-location"
                        aria-label={w("查看存储位置说明")}
                      >
                        <HardDrive aria-hidden="true" />
                        <span className="truncate">
                          {vault ||
                            (defaultsLoading
                              ? w("正在准备默认目录…")
                              : w("请设置存储位置"))}
                        </span>
                        <Info aria-hidden="true" className="ml-auto" />
                      </Button>
                    }
                  >
                    <p className="font-medium">{w("知识库存储目录")}</p>
                    <p className="break-all">{vault || w("尚未设置")}</p>
                    <p className="text-muted-foreground">
                      {w(
                        "正文、修订和数据库保存在此目录，点击创建时才写入。可通过“项目设置”修改。"
                      )}
                    </p>
                  </InfoHoverCard>
                  {pathError && (
                    <p className="plan-muted">
                      {w("默认目录暂不可用，请在项目设置中填写存储位置。")}
                    </p>
                  )}
                  <div className="plan-row plan-spread">
                    <ActionDialog
                      title={w("项目设置")}
                      description={w(
                        "调整知识库存储目录、项目 ID 与模型权限。"
                      )}
                      busy={busy}
                      open={custom}
                      onOpenChange={(next) => {
                        setCustom(next);
                        if (next) setSettingsError("");
                      }}
                      trigger={
                        <Button variant="ghost" size="sm" type="button">
                          <Settings2 aria-hidden="true" />
                          {w("项目设置")}
                        </Button>
                      }
                    >
                      <form
                        className="plan-form"
                        onSubmit={(event) => {
                          event.preventDefault();
                          const invalid = entryValidation(vault, createId);
                          if (invalid) setSettingsError(invalid);
                          else {
                            setSettingsError("");
                            setCustom(false);
                          }
                        }}
                      >
                        {settingsError && (
                          <p
                            ref={settingsErrorRef}
                            tabIndex={-1}
                            role="alert"
                            className="plan-error"
                          >
                            {settingsError}
                          </p>
                        )}
                        {pathError && <Hint>{pathError}</Hint>}
                        <FormFieldset disabled={busy} className="plan-form">
                          <Label className="plan-field-wide">
                            {w("知识库存储目录")}
                            <PathInput
                              value={vault}
                              onValueChange={(value) => {
                                changeVault(value);
                                setSettingsError("");
                              }}
                              placeholder={w(
                                "例如 D:\\ProjectKnowledge，使用新目录或空目录"
                              )}
                            />
                          </Label>
                          <Button
                            variant="outline"
                            size="sm"
                            className="self-start"
                            type="button"
                            disabled={!defaultVault}
                            onClick={() => {
                              changeVault(defaultVault);
                              setSettingsError("");
                            }}
                          >
                            {w("使用默认目录")}
                          </Button>
                          <Label>
                            {w("项目 ID")}
                            <Input
                              value={createId}
                              onChange={(event) => {
                                setCreateId(event.target.value);
                                setSettingsError("");
                              }}
                              autoComplete="off"
                            />
                          </Label>
                          <p className="plan-muted">
                            {w(
                              "ID 已自动生成，供 Agent 和仓库绑定使用；项目名称可使用中文。"
                            )}
                          </p>
                          <Label className="plan-check">
                            <FormCheckbox
                              checked={cloud}
                              onCheckedChange={(checked) =>
                                setCloud(checked === true)
                              }
                            />
                            {w("允许此项目使用云端模型")}
                          </Label>
                          <p className="plan-muted">
                            {w(
                              "默认使用本机关键词检索，创建后可在“设置与工具”的“模型与索引”配置服务。"
                            )}
                          </p>
                          <DialogFooter>
                            <Button type="submit">{w("完成设置")}</Button>
                          </DialogFooter>
                        </FormFieldset>
                      </form>
                    </ActionDialog>
                    <Button
                      variant="default"
                      disabled={defaultsLoading && !vault}
                    >
                      <Plus size={16} aria-hidden="true" />
                      {busy ? w("正在创建…") : w("创建并进入")}
                    </Button>
                  </div>
                </FormFieldset>
              </form>
            ) : (
              <form
                className="plan-form"
                aria-label={w("打开已有项目")}
                onSubmit={(event) => {
                  event.preventDefault();
                  void act(() => open(false));
                }}
              >
                <FormFieldset disabled={busy} className="plan-form">
                  <Label className="plan-field-wide">
                    {w("知识库存储目录")}
                    <PathInput
                      required
                      value={vault}
                      onValueChange={changeVault}
                      placeholder={w("包含 vault.json 的目录")}
                    />
                  </Label>
                  <div className="plan-row">
                    <Button
                      variant="outline"
                      size="sm"
                      type="button"
                      onClick={() =>
                        void act(async () => {
                          const invalid = entryValidation(vault, "placeholder");
                          if (invalid) {
                            setError(invalid);
                            return;
                          }
                          const values = await request<
                            { project_id: string; name: string }[]
                          >("projects", { vault: vault.trim() });
                          setProjects(values);
                          if (
                            !values.some((item) => item.project_id === openId)
                          )
                            setOpenId(values[0]?.project_id ?? "");
                        })
                      }
                    >
                      <RefreshCw size={16} aria-hidden="true" />
                      {w("读取项目列表")}
                    </Button>
                    {defaultVault && (
                      <Button
                        variant="ghost"
                        size="sm"
                        type="button"
                        onClick={() => changeVault(defaultVault)}
                      >
                        {w("使用默认目录")}
                      </Button>
                    )}
                  </div>
                  <Label>
                    {w("选择已有项目")}
                    <SearchCombobox
                      label={w("选择已有项目")}
                      value={projectKey(vault, openId)}
                      placeholder={openId || w("搜索或选择项目")}
                      searchPlaceholder={w("搜索名称、项目 ID 或路径…")}
                      emptyText={
                        projects === null
                          ? w(
                              "没有匹配项目，请读取当前目录的项目列表或修改存储目录"
                            )
                          : w("没有匹配项目，可手动输入 ID")
                      }
                      groups={[
                        {
                          label: w("最近使用"),
                          items: recent.map(projectItem),
                        },
                        {
                          label: w("本项目计划"),
                          items: suggested
                            .filter(
                              (item) =>
                                !historyKeys.has(
                                  projectKey(item.vault, item.project_id)
                                )
                            )
                            .map(projectItem),
                        },
                        {
                          label: w("当前目录"),
                          items: listed
                            .filter(
                              (item) =>
                                !knownKeys.has(
                                  projectKey(item.vault, item.project_id)
                                )
                            )
                            .map(projectItem),
                        },
                      ]}
                      onValueChange={(key) => {
                        const selected = choices.find(
                          (item) =>
                            projectKey(item.vault, item.project_id) === key
                        );
                        if (selected) {
                          if (
                            projectKey(selected.vault, "") !==
                            projectKey(vault, "")
                          )
                            changeVault(selected.vault);
                          setOpenId(selected.project_id);
                        }
                      }}
                      footer={
                        recent.length > 0 && (
                          <Button
                            variant="ghost"
                            type="button"
                            className="justify-start"
                            onClick={() => {
                              clearRecentProjects();
                              setRecent([]);
                            }}
                          >
                            {w("清空最近使用记录")}
                          </Button>
                        )
                      }
                    />
                  </Label>
                  <p className="plan-muted">
                    {w(
                      "项目列表只读取上方目录；其他知识库可修改目录，或从最近使用中选择。"
                    )}
                  </p>
                  {openId && (
                    <p className="plan-muted plan-break">
                      {w("将打开：")}
                      {openId} · {vault}
                    </p>
                  )}
                  {projects?.length === 0 && (
                    <Hint>
                      {w("此目录没有已注册项目。可切换“新建项目”创建。")}
                    </Hint>
                  )}
                  <div className="plan-row plan-spread">
                    <ActionDialog
                      title={w("手动输入项目 ID")}
                      description={w(
                        "填写已有项目的 ID，返回后点击“打开项目”。"
                      )}
                      busy={busy}
                      open={manualOpen}
                      onOpenChange={setManualOpen}
                      trigger={
                        <Button variant="ghost" size="sm" type="button">
                          <Pencil aria-hidden="true" />
                          {w("手动输入 ID")}
                        </Button>
                      }
                    >
                      <form
                        className="plan-form"
                        onSubmit={(event) => {
                          event.preventDefault();
                          setManualOpen(false);
                        }}
                      >
                        <FormFieldset disabled={busy} className="plan-form">
                          <Label>
                            {w("项目 ID")}
                            <Input
                              required
                              value={openId}
                              onChange={(event) =>
                                setOpenId(event.target.value)
                              }
                              autoComplete="off"
                              placeholder={w("从列表选择，或输入已有项目 ID")}
                            />
                          </Label>
                          <DialogFooter>
                            <Button type="submit">{w("使用此 ID")}</Button>
                          </DialogFooter>
                        </FormFieldset>
                      </form>
                    </ActionDialog>
                    <Button variant="default">
                      <FolderOpen size={16} aria-hidden="true" />
                      {busy ? w("正在打开项目…") : w("打开项目")}
                    </Button>
                  </div>
                </FormFieldset>
              </form>
            )}
          </TabsContent>
        </Card>
      </Tabs>
      <ActionDialog
        title={w("从已绑定的仓库打开")}
        description={w(
          "读取仓库中的 .agent/project-link.json，连接它指向的本机知识库。"
        )}
        busy={busy}
        open={repositoryOpen}
        onOpenChange={(next) => {
          setRepositoryOpen(next);
          if (next) setRepositoryError("");
        }}
        trigger={
          <Button
            variant="ghost"
            size="sm"
            className="self-start"
            type="button"
          >
            <GitBranch aria-hidden="true" />
            {w("从已绑定的仓库打开")}
          </Button>
        }
      >
        <form
          className="plan-form"
          onSubmit={(event) => {
            event.preventDefault();
            void act(async () => {
              opened(
                await request<Session>("open_repository", {
                  repository: repository.trim(),
                })
              );
            }, "repository");
          }}
        >
          {repositoryError && (
            <p
              ref={repositoryErrorRef}
              tabIndex={-1}
              role="alert"
              className="plan-error"
            >
              {repositoryError}
            </p>
          )}
          <FormFieldset disabled={busy} className="plan-form">
            <Label>
              {w("仓库根目录")}
              <PathInput
                required
                value={repository}
                onValueChange={setRepository}
                placeholder={w("含 .agent/project-link.json 的仓库")}
              />
            </Label>
            <DialogFooter>
              <DialogClose asChild>
                <Button variant="outline" type="button" disabled={busy}>
                  {w("取消")}
                </Button>
              </DialogClose>
              <Button>{busy ? w("正在打开…") : w("读取绑定并打开")}</Button>
            </DialogFooter>
          </FormFieldset>
        </form>
      </ActionDialog>
      {busy && <p role="status">{w("正在处理本机项目数据…")}</p>}
    </section>
  );
}
