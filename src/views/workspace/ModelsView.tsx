import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import {
  Table,
  TableHeader,
  TableRow,
  TableHead,
  TableBody,
  TableCell,
} from "@/components/ui/table";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { FormInput as Input } from "./controls";
import {
  FormFieldset,
  FormCheckbox,
  FormSelect,
  Choice,
  DetailDialog,
} from "./controls";
import { useEffect, useState, useId, useRef } from "react";
import { useParams } from "react-router";
import {
  draftList,
  saveDraft,
  removeDraft,
  type LocalDraft,
} from "@/lib/route-state";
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
  scoped,
  errorText,
  getEmbeddingStates,
  type IndexStatus,
  type ModelConfig,
} from "@/lib/plan-api";
import { desiredModel } from "@/lib/plan-forms";
import useOperation from "./useOperation";
import { Hint, IconAction } from "./feedback";
import { RefreshCw } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Progress } from "@/components/ui/progress";
import { useTableLayout } from "./TableLayout";

const emptyConfig: ModelConfig = {
  endpoint: "",
  space: {
    provider: "",
    model: "",
    dimensions: 0,
    preprocessing: "raw-v1",
    location: "local",
  },
  api_key_env: null,
  timeout_ms: 10000,
};
interface ModelDraft {
  space: ModelConfig["space"];
  timeout_ms: number;
  enabled: boolean;
}
function isModelDraft(value: unknown): value is ModelDraft {
  if (!value || typeof value !== "object") return false;
  const draft = value as ModelDraft;
  return (
    typeof draft.enabled === "boolean" &&
    Number.isFinite(draft.timeout_ms) &&
    !!draft.space &&
    typeof draft.space.provider === "string" &&
    typeof draft.space.model === "string" &&
    typeof draft.space.preprocessing === "string" &&
    Number.isFinite(draft.space.dimensions) &&
    ["local", "cloud"].includes(draft.space.location)
  );
}
const getJobNames = (): Record<string, string> => ({
  pending: w("待处理"),
  running: w("处理中"),
  done: w("完成"),
  failed: w("失败"),
  stale: w("已过期"),
});
const getFailureHints = (): Record<string, string> => ({
  EMBEDDING_RESPONSE_FORMAT: w(
    "响应格式不匹配。Ollama 使用 /api/embed，兼容服务使用 /v1/embeddings。"
  ),
  EMBEDDING_VECTOR_INVALID: w(
    "返回向量的维度或数值无效，请核对模型实际维度（bge-m3 为 1024）。"
  ),
  EMBEDDING_RESPONSE_COUNT: w(
    "返回向量的数量或顺序不完整，请检查服务的批量输入支持。"
  ),
  MODEL_KEY_MISSING: w("密钥环境变量未设置或为空，请检查启动应用的环境。"),
  MODEL_CONNECTION_FAILED: w(
    "连接失败或超时，请检查服务地址、运行状态和超时设置。"
  ),
  MODEL_HTTP_NOT_FOUND: w(
    "接口或模型不存在（HTTP 404），请检查完整地址与已安装的模型名称。"
  ),
  MODEL_HTTP_AUTH: w("服务拒绝认证（HTTP 401/403），请检查密钥与权限。"),
  MODEL_HTTP_BAD_REQUEST: w(
    "服务拒绝输入（HTTP 400），请检查模型、接口及输入长度限制。"
  ),
  MODEL_HTTP_ERROR: w("模型服务返回 HTTP 错误，请检查服务状态。"),
  MODEL_RESPONSE_TOO_LARGE: w(
    "响应超过大小限制，请检查模型维度和服务返回格式。"
  ),
  MODEL_UNAVAILABLE: w(
    "模型请求失败，请检查接口、模型和维度，勾选重试以重新获取失败原因。"
  ),
});
export default function ModelsView({
  session,
  allowCloud,
  onBusy,
  onDirty,
  guard,
}: {
  session: string;
  allowCloud: boolean;
  onBusy: (busy: boolean) => void;
  onDirty: (dirty: boolean) => void;
  guard: (action: () => void) => void;
}) {
  const w = useWorkspaceI18n();
  const formId = useId();
  const { projectKey } = useParams();
  const baseline = useRef(emptyConfig);
  const draftId = useRef<string>(crypto.randomUUID());
  const draftRevision = useRef(0);
  const restoredDraft = useRef<LocalDraft<ModelDraft> | null>(null);
  const [drafts, setDrafts] = useState<LocalDraft<ModelDraft>[]>([]);
  const [draftNotice, setDraftNotice] = useState("");
  const [index, setIndex] = useState<IndexStatus | null>(null);
  const [config, setConfig] = useState<ModelConfig>(emptyConfig);
  const [revision, setRevision] = useState<number | null>(null);
  const [enabled, setEnabled] = useState(false);
  const [configDirty, setConfigDirty] = useState(false);
  const [key, setKey] = useState(crypto.randomUUID());
  const [loading, setLoading] = useState(true);
  const [initialError, setInitialError] = useState("");
  const [count, setCount] = useState(4);
  const [retry, setRetry] = useState(false);
  const [confirmRebuild, setConfirmRebuild] = useState(false);
  const [panel, setPanel] = useState<"config" | "index" | null>(null);
  const op = useOperation(onBusy);
  const layout = useTableLayout(projectKey ?? session, "model-generations", [
    { id: "model", label: w("模型"), width: 240 },
    { id: "use", label: w("用途"), width: 130 },
    { id: "jobs", label: w("索引任务"), width: 240 },
  ]);
  useEffect(() => {
    if (projectKey)
      setDrafts(
        draftList(localStorage, projectKey, "model-parameters", isModelDraft)
      );
  }, [projectKey]);
  useEffect(() => {
    if (!configDirty || !projectKey || revision === null) return;
    const stored = saveDraft(localStorage, projectKey, "model-parameters", {
      id: draftId.current,
      revision: draftRevision.current + 1,
      base: revision,
      saved: Date.now(),
      value: { space: config.space, timeout_ms: config.timeout_ms, enabled },
    });
    if (stored) draftRevision.current++;
    const unsavedConnection =
      config.endpoint !== baseline.current.endpoint ||
      config.api_key_env !== baseline.current.api_key_env;
    onDirty(!stored || unsavedConnection);
    setDraftNotice(
      stored
        ? w(
            "模型参数已保存到本机。地址和认证来源不写入草稿，修改它们仍需先提交或保留当前页。"
          )
        : w("模型参数草稿保存失败，请保留当前页。")
    );
  }, [configDirty, projectKey, revision, config, enabled, onDirty, w]);
  const failures = index?.failures ?? [];
  const failureDetails = failures.length > 0 && (
    <div className="plan-form" role="status" aria-label={w("索引失败原因")}>
      <p className="plan-muted">
        {w("失败任务（最多显示 10 条）。修正后勾选“同时重试失败任务”。")}
      </p>
      <ul className="space-y-2 text-sm">
        {failures.map((failure, position) => (
          <li key={`${failure.document_id}-${failure.revision}-${position}`}>
            <p className="font-medium">
              {failure.document_id}@{failure.revision}
            </p>
            <p>
              {getFailureHints()[failure.code] ??
                getFailureHints().MODEL_UNAVAILABLE}
            </p>
            <small className="plan-muted">{failure.code}</small>
          </li>
        ))}
      </ul>
    </div>
  );
  const feedback = (
    <>
      {op.error && <Hint error>{op.error}</Hint>}
      {op.message && <Hint>{op.message}</Hint>}
    </>
  );
  function openPanel(next: "config" | "index", open: boolean) {
    setPanel((current) => (open ? next : current === next ? null : current));
    if (open) {
      op.setError("");
      op.setMessage("");
    }
  }
  useEffect(() => {
    let live = true;
    void scoped<IndexStatus>(session, "index_status")
      .then((value) => {
        if (live) {
          const model = desiredModel(value);
          setIndex(value);
          setRevision(value.config_revision);
          setConfig(model ?? emptyConfig);
          baseline.current = model ?? emptyConfig;
          setEnabled(!!model);
        }
      })
      .catch((error) => {
        if (live) setInitialError(errorText(error));
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [session]);
  function changed(next: ModelConfig) {
    setConfig(next);
    setConfigDirty(true);
    setKey(crypto.randomUUID());
    onDirty(true);
  }
  return (
    <section className="plan-section">
      <div className="plan-row plan-spread">
        <div className="flex min-w-0 items-center gap-1">
          <h2>{w("模型与索引")}</h2>
          <Hint>
            {w(
              "Embeddings 把正文与问题转为向量，用于按含义召回资料。无需配置模型也可使用关键词检索。"
            )}
          </Hint>
          {initialError && (
            <Hint error>
              {initialError}
              {w("。请使用“重新载入配置”重试。")}
            </Hint>
          )}
          {draftNotice && <Hint>{draftNotice}</Hint>}
          {configDirty && (
            <Hint>{w("模型配置有未保存的修改，可重新打开配置继续编辑。")}</Hint>
          )}
          {!panel && feedback}
        </div>
        <div className="flex items-center gap-1">
          <Hint>
            {w("本项目")}
            {allowCloud ? w("允许配置云端模型") : w("仅允许配置本地模型")}
            {w(
              "。 保存配置不会发起模型请求；手动运行索引会发送正文，混合检索会发送问题。软件不会下载或启动模型。"
            )}
          </Hint>
          <IconAction
            label={w("刷新索引状态")}
            disabled={op.busy || loading}
            onClick={() =>
              void op.run(async () => {
                setIndex(await scoped<IndexStatus>(session, "index_status"));
              })
            }
          >
            <RefreshCw />
          </IconAction>
        </div>
      </div>
      {loading && <p role="status">{w("读取项目配置…")}</p>}
      {!!drafts.length && (
        <DetailDialog
          title={w("本机模型参数草稿 · {0}", [drafts.length])}
          description={w(
            "仅恢复参数，不应用配置，不连接模型。地址和认证来源仍需核对。"
          )}
          busy={op.busy}
        >
          {drafts.map((draft) => (
            <div key={draft.id} className="grid gap-2 border-b pb-2">
              <p>
                {draft.value.space.model || w("未填模型")} · r{draft.base}
                {draft.base !== revision ? w("（基线变化）") : ""}
              </p>
              <pre className="text-xs whitespace-pre-wrap">
                {JSON.stringify(draft.value, null, 2)}
              </pre>
              <div className="flex gap-2">
                <Button
                  size="sm"
                  disabled={draft.base !== revision}
                  onClick={() => {
                    restoredDraft.current = draft;
                    setConfig((value) => ({
                      ...value,
                      space: draft.value.space,
                      timeout_ms: draft.value.timeout_ms,
                    }));
                    setEnabled(draft.value.enabled);
                    setConfigDirty(true);
                    setKey(crypto.randomUUID());
                    setPanel("config");
                    setDrafts([]);
                  }}
                >
                  {w("恢复参数")}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => {
                    if (
                      projectKey &&
                      removeDraft(
                        localStorage,
                        projectKey,
                        "model-parameters",
                        draft.id,
                        draft.revision
                      )
                    )
                      setDrafts((old) =>
                        old.filter((item) => item.id !== draft.id)
                      );
                  }}
                >
                  {w("删除草稿")}
                </Button>
              </div>
            </div>
          ))}
        </DetailDialog>
      )}
      {index && (
        <>
          <div className="flex flex-wrap items-center gap-2 text-xs">
            <Badge variant="outline">
              {getEmbeddingStates()[index.embedding_state] ??
                index.embedding_state}
            </Badge>
            <span>
              {w("向量覆盖")}
              {index.vector_covered_documents}/{index.active_documents}
            </span>
            <Progress
              className="w-24"
              value={
                index.active_documents
                  ? (index.vector_covered_documents / index.active_documents) *
                    100
                  : 0
              }
              aria-label={w("向量覆盖率")}
            />
            <span className="text-muted-foreground">
              {w("关键词未覆盖")}
              {index.lexical_uncovered} {w("· 配置 r")}
              {index.config_revision}
            </span>
          </div>
          <div className="plan-table-toolbar">
            <h3 className="mr-auto">{w("模型代次")}</h3>
            <Hint>
              {w("当前期望与服务中的代次；新代次准备好后才切换。切片器")}{" "}
              {index.chunker}
              {w("，读取序列")}
              {index.project_sequence}
              {w("。")}
            </Hint>
            {layout.controls}
          </div>
          <div className="plan-table-wrap">
            <Table style={layout.style}>
              {layout.colgroup}
              <TableHeader>
                <TableRow>
                  <TableHead>{w("模型 / 代次")}</TableHead>
                  <TableHead>{w("用途")}</TableHead>
                  <TableHead>{w("索引任务")}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {index.generations.length === 0 && (
                  <TableRow>
                    <TableCell
                      colSpan={3}
                      className="text-muted-foreground h-20 text-center whitespace-normal"
                    >
                      {w("尚未启用模型代次，请先配置模型。")}
                    </TableCell>
                  </TableRow>
                )}
                {index.generations.map((item) => (
                  <TableRow key={item.id}>
                    <TableCell className="align-top break-words whitespace-normal">
                      {item.config.space.model}
                      <br />
                      <small className="plan-muted plan-break">{item.id}</small>
                    </TableCell>
                    <TableCell className="align-top break-words whitespace-normal">
                      {item.id === index.active_generation ? w("服务中 ") : ""}
                      {item.id === index.desired_generation
                        ? w("期望启用 ")
                        : ""}
                      <br />
                      <small>{item.state}</small>
                    </TableCell>
                    <TableCell>
                      <div className="flex flex-wrap gap-1">
                        {Object.entries(getJobNames()).map(([state, label]) => (
                          <Badge key={state} variant="secondary">
                            {label} {item.jobs[state] ?? 0}
                          </Badge>
                        ))}
                      </div>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </div>
        </>
      )}
      <div className="plan-row">
        {failureDetails && (
          <DetailDialog
            title={w("索引失败详情")}
            description={w("查看持久化失败原因与重试提示。")}
            busy={op.busy}
          >
            {failureDetails}
          </DetailDialog>
        )}
        <DetailDialog
          title={w("项目模型配置")}
          footer={
            <>
              {feedback}
              <Button
                variant="default"
                type="submit"
                form={formId}
                disabled={op.busy || loading || revision === null}
              >
                {op.busy
                  ? w("保存中…")
                  : enabled
                    ? w("保存模型配置")
                    : w("保存并禁用向量模型")}
              </Button>
            </>
          }
          description={w(
            "配置本地或云端 embeddings 服务。关闭弹窗会保留本页未保存的输入。"
          )}
          busy={op.busy}
          open={panel === "config"}
          onOpenChange={(open) => openPanel("config", open)}
        >
          <form
            id={formId}
            className="plan-form"
            onSubmit={(e) => {
              e.preventDefault();
              void op.run(async () => {
                if (revision === null) throw new Error(w("请先载入配置。"));
                const receipt = await scoped<{ revision: number }>(
                  session,
                  "configure_model",
                  {
                    change: {
                      expected_revision: revision,
                      idempotency_key: key,
                      config: enabled ? config : null,
                    },
                  }
                );
                setRevision(receipt.revision);
                baseline.current = config;
                if (projectKey) {
                  removeDraft(
                    localStorage,
                    projectKey,
                    "model-parameters",
                    draftId.current,
                    draftRevision.current
                  );
                  if (restoredDraft.current)
                    removeDraft(
                      localStorage,
                      projectKey,
                      "model-parameters",
                      restoredDraft.current.id,
                      restoredDraft.current.revision
                    );
                }
                draftId.current = crypto.randomUUID();
                draftRevision.current = 0;
                restoredDraft.current = null;
                setConfigDirty(false);
                setKey(crypto.randomUUID());
                onDirty(false);
                op.setMessage(
                  w(
                    "模型配置已保存。启用配置后请手动运行索引；本次未连接模型服务。"
                  )
                );
                setIndex(await scoped<IndexStatus>(session, "index_status"));
              });
            }}
          >
            <div className="plan-row plan-spread">
              <h3>{w("项目模型配置")}</h3>
              <Button
                variant="outline"
                type="button"
                disabled={op.busy || loading}
                onClick={() =>
                  guard(
                    () =>
                      void op.run(async () => {
                        const value = await scoped<IndexStatus>(
                          session,
                          "index_status"
                        );
                        const model = desiredModel(value);
                        setIndex(value);
                        setRevision(value.config_revision);
                        setConfig(model ?? emptyConfig);
                        baseline.current = model ?? emptyConfig;
                        setEnabled(!!model);
                        setConfigDirty(false);
                        setKey(crypto.randomUUID());
                        onDirty(false);
                        setInitialError("");
                      })
                  )
                }
              >
                {w("重新载入配置")}
              </Button>
            </div>
            <p className="plan-muted">
              {w("表单基于配置 r")}
              {revision ?? w("未知")}
              {w("。冲突时保留输入；重新载入配置会替换当前表单。")}
            </p>
            <FormFieldset
              disabled={op.busy || loading || revision === null}
              className="plan-form"
            >
              <Label className="plan-check">
                <FormCheckbox
                  checked={enabled}
                  onCheckedChange={(checked) => {
                    setEnabled(checked === true);
                    setConfigDirty(true);
                    setKey(crypto.randomUUID());
                    onDirty(true);
                  }}
                />
                {w("启用向量模型")}
              </Label>
              {!enabled && (
                <p className="plan-muted">
                  {w("保存后禁用向量模型与当前代次，继续保留关键词检索。")}
                </p>
              )}
              <FormFieldset
                disabled={!enabled}
                className="plan-form plan-model-fields"
              >
                <div className="plan-fields">
                  <Label>
                    {w("模型位置")}
                    <FormSelect
                      aria-label={w("模型位置")}
                      value={config.space.location}
                      onValueChange={(value) =>
                        changed({
                          ...config,
                          space: {
                            ...config.space,
                            location: value as "local" | "cloud",
                          },
                        })
                      }
                    >
                      <Choice value="local">{w("本地（回环地址）")}</Choice>
                      <Choice value="cloud" disabled={!allowCloud}>
                        {w("云端 HTTPS")}
                        {!allowCloud ? w("（项目未授权）") : ""}
                      </Choice>
                    </FormSelect>
                  </Label>
                  <Label>
                    {w("服务标识")}
                    <Input
                      required
                      value={config.space.provider}
                      onChange={(e) =>
                        changed({
                          ...config,
                          space: { ...config.space, provider: e.target.value },
                        })
                      }
                      placeholder={w("自定义标识，用于区分向量空间")}
                    />
                  </Label>
                </div>
                <Label className="plan-field-wide">
                  {w("Embeddings 完整接口地址")}
                  <Input
                    required
                    type="url"
                    value={config.endpoint}
                    onChange={(e) =>
                      changed({ ...config, endpoint: e.target.value })
                    }
                    placeholder={w("包含 embeddings 路径的完整 URL")}
                  />
                </Label>
                <p className="plan-muted">
                  {w(
                    "Ollama 原生接口示例：http://localhost:11434/api/embed；也支持 /v1/embeddings 兼容接口。完整路径决定请求格式，服务标识仅用于区分向量空间。"
                  )}
                </p>
                <div className="plan-fields">
                  <Label>
                    {w("模型名称")}
                    <Input
                      required
                      value={config.space.model}
                      onChange={(e) =>
                        changed({
                          ...config,
                          space: { ...config.space, model: e.target.value },
                        })
                      }
                      placeholder={w("服务支持的 embeddings 模型")}
                    />
                  </Label>
                  <Label>
                    {w("向量维度")}
                    <Input
                      required
                      type="number"
                      min={1}
                      max={8192}
                      step={1}
                      value={config.space.dimensions || ""}
                      onChange={(e) =>
                        changed({
                          ...config,
                          space: {
                            ...config.space,
                            dimensions: Number(e.target.value),
                          },
                        })
                      }
                      placeholder={w("填写模型实际返回的维度")}
                    />
                  </Label>
                </div>
                <div className="plan-fields">
                  <Label>
                    {w("预处理标识")}
                    <Input
                      required
                      value={config.space.preprocessing}
                      onChange={(e) =>
                        changed({
                          ...config,
                          space: {
                            ...config.space,
                            preprocessing: e.target.value,
                          },
                        })
                      }
                    />
                  </Label>
                  <Label>
                    {w("超时（毫秒）")}
                    <Input
                      required
                      type="number"
                      min={100}
                      max={30000}
                      step={1}
                      value={config.timeout_ms}
                      onChange={(e) =>
                        changed({
                          ...config,
                          timeout_ms: Number(e.target.value),
                        })
                      }
                    />
                  </Label>
                </div>
                <Label>
                  {w("API 密钥环境变量名（可选）")}
                  <Input
                    value={config.api_key_env ?? ""}
                    onChange={(e) =>
                      changed({
                        ...config,
                        api_key_env: e.target.value || null,
                      })
                    }
                    autoComplete="off"
                    placeholder={w("仅填写环境变量名，例如 MY_EMBEDDINGS_KEY")}
                  />
                </Label>
                <Hint>
                  {w(
                    "仅填写变量名。密钥由 Agent 服务进程的环境读取，修改环境变量后需重启服务。"
                  )}
                </Hint>
              </FormFieldset>
            </FormFieldset>
          </form>
        </DetailDialog>
        <DetailDialog
          title={w("手动处理索引")}
          description={w("按批次处理持久化索引任务，或重建派生索引。")}
          busy={op.busy}
          open={panel === "index"}
          onOpenChange={(open) => openPanel("index", open)}
        >
          {configDirty && (
            <Hint>
              {w("模型配置尚未保存。请先保存或重新载入配置，再运行索引。")}
            </Hint>
          )}
          <p className="plan-muted">
            {w(
              "索引任务随文档变化持久化。当前没有常驻后台处理器；每次运行处理有限数量的文档。失败后检查服务与环境变量，再勾选重试。"
            )}
          </p>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void op.run(async () => {
                const value = await scoped<{
                  outcomes: Record<string, number>;
                  status: IndexStatus;
                }>(session, "index_run", {
                  max_documents: count,
                  retry_failed: retry,
                });
                setIndex(value.status);
                op.setMessage(
                  Object.entries(value.outcomes)
                    .map(
                      ([state, total]) =>
                        `${getJobNames()[state] ?? state} ${total}`
                    )
                    .join("；") || w("本次没有可处理的索引任务。")
                );
              });
            }}
          >
            <FormFieldset
              disabled={
                op.busy || loading || configDirty || !index?.desired_generation
              }
              className="plan-form"
            >
              <Label>
                {w("本次最多文档数")}
                <Input
                  required
                  type="number"
                  min={1}
                  max={16}
                  step={1}
                  value={count}
                  onChange={(e) => setCount(Number(e.target.value))}
                />
              </Label>
              <Label className="plan-check">
                <FormCheckbox
                  checked={retry}
                  onCheckedChange={(checked) => setRetry(checked === true)}
                />
                {w("同时重试失败任务")}
              </Label>
              <Button variant="outline">
                {op.busy ? w("处理中…") : w("运行本批索引（调用模型）")}
              </Button>
            </FormFieldset>
          </form>
          <div className="plan-row">
            <Button
              variant="outline"
              disabled={op.busy || loading || configDirty}
              onClick={() => setConfirmRebuild(true)}
            >
              {w("重建派生索引…")}
            </Button>
          </div>
          {feedback}
          {failureDetails}
        </DetailDialog>
      </div>
      <AlertDialog open={confirmRebuild} onOpenChange={setConfirmRebuild}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{w("重建派生检索索引？")}</AlertDialogTitle>
            <AlertDialogDescription>
              {w(
                "将清除向量与缓存、重建关键词切片，并重新排队模型索引任务。保留文档、关系、任务与修订历史。此操作不会调用模型，之后需手动运行索引。"
              )}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{w("取消")}</AlertDialogCancel>
            <AlertDialogAction
              onClick={() =>
                void op.run(async () => {
                  setIndex(await scoped<IndexStatus>(session, "index_rebuild"));
                  op.setMessage(
                    w("派生索引已重建。需要向量时请手动处理模型索引任务。")
                  );
                })
              }
            >
              {w("确认重建")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  );
}
