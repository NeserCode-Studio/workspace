import { formatWorkspaceDate } from "@/lib/workspace-i18n";
import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint, IconAction } from "./feedback";
import {
  Table,
  TableCaption,
  TableHeader,
  TableRow,
  TableHead,
  TableBody,
  TableCell,
} from "@/components/ui/table";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { FormInput as Input } from "./controls";
import { Network, RefreshCw } from "lucide-react";
import { FormSelect, Choice, FormCheckbox, DetailDialog } from "./controls";
import { useEffect, useId, useState } from "react";
import { Link, useParams, useSearchParams } from "react-router";
import {
  errorText,
  getKinds,
  getStatuses,
  getRelationKinds,
  getTaskStatuses,
  scoped,
  type GraphMode,
  type GraphSnapshot,
} from "@/lib/plan-api";
import GraphCanvas from "./GraphCanvas";

const getModes = (): Record<GraphMode, string> => ({
  architecture: w("模块架构"),
  tasks: w("任务依赖"),
  trace: w("需求追踪"),
  impact: w("影响范围"),
});

export default function GraphView({
  session,
  onOpen,
  onDirty,
  guard,
}: {
  session: string;
  onOpen: (id: string) => void;
  onBusy?: (busy: boolean) => void;
  onDirty?: (dirty: boolean) => void;
  guard?: (action: () => void) => void;
}) {
  const w = useWorkspaceI18n();
  const [params, setParams] = useSearchParams();
  const { projectKey = "legacy" } = useParams();
  const scopeFormId = useId();
  const rawMode = params.get("graph") ?? "architecture";
  const mode: GraphMode = Object.prototype.hasOwnProperty.call(
    getModes(),
    rawMode
  )
    ? (rawMode as GraphMode)
    : "architecture";
  const root = params.get("root") ?? "";
  const depth = ["1", "2", "3"].includes(params.get("depth") ?? "")
    ? Number(params.get("depth"))
    : 1;
  const inactive = params.get("inactive") === "1";
  const [rootInput, setRootInput] = useState(root);
  const [result, setResult] = useState<{
    key: string;
    data: GraphSnapshot;
  } | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [refresh, setRefresh] = useState(0);
  const direction = params.get("direction") === "TB" ? "TB" : "LR";
  const annotationBusy = false;
  function afterDiscard(action: () => void) {
    const proceed = () => {
      onDirty?.(false);
      action();
    };
    if (guard) guard(proceed);
    else proceed();
  }
  const list = params.get("display") === "list";
  const query = {
    view: mode,
    root: root || null,
    depth,
    include_inactive: inactive,
    limit: 80,
  };
  const key = JSON.stringify([session, query]);
  const snapshot = result?.key === key ? result.data : null;
  const selectedId = params.get("node") ?? snapshot?.root ?? null;
  const selected = snapshot?.nodes.find(
    (node) => node.document_id === selectedId
  );
  useEffect(() => {
    setRootInput(root);
  }, [root]);
  useEffect(() => {
    let live = true;
    if (mode === "impact" && !root) {
      setLoading(false);
      setError("");
      return;
    }
    setLoading(true);
    setError("");
    const query = {
      view: mode,
      root: root || null,
      depth,
      include_inactive: inactive,
      limit: 80,
    };
    void scoped<GraphSnapshot>(session, "graph", { query })
      .then((data) => {
        if (live) setResult({ key, data });
      })
      .catch((error) => {
        if (live) setError(errorText(error));
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [session, mode, root, depth, inactive, key, refresh]);
  function update(patch: Record<string, string | null>) {
    afterDiscard(() => {
      const next = new URLSearchParams(params);
      for (const [name, value] of Object.entries(patch)) {
        if (value) next.set(name, value);
        else next.delete(name);
      }
      setParams(next);
    });
  }
  function select(id: string) {
    update({ node: id, evidence: null, er: null });
  }
  const evidenceId = params.get("evidence");
  const evidenceRevision = Number(params.get("er"));
  const evidence = selected?.task?.evidence.find(
    (item) =>
      item.document_id === evidenceId && item.revision === evidenceRevision
  );
  const reader = evidence ?? selected;
  return (
    <section
      className="plan-graph-view flex flex-col gap-2 sm:gap-3"
      aria-label={w("项目结构图")}
      aria-busy={annotationBusy}
    >
      <div className="plan-row plan-spread">
        <div>
          <h2>{w("结构图")}</h2>
          <p className="plan-muted">
            {w("图来自已登记的设计和关系，未自动核对代码现状。")}
          </p>
        </div>
      </div>
      <form
        id={scopeFormId}
        className="flex flex-wrap items-center gap-2 [&_button]:h-8 [&_button]:min-h-8 [&_button]:text-xs [&_button]:sm:text-sm"
        onSubmit={(event) => {
          event.preventDefault();
          update({
            root: rootInput.trim() || null,
            node: null,
            evidence: null,
            er: null,
          });
        }}
      >
        <Label className="flex-row items-center gap-2">
          {w("图形")}
          <FormSelect
            aria-label={w("图形")}
            value={mode}
            onValueChange={(value) =>
              update({
                graph: value,
                root: null,
                node: null,
                evidence: null,
                er: null,
              })
            }
          >
            {Object.entries(getModes()).map(([value, title]) => (
              <Choice value={value} key={value}>
                {title}
              </Choice>
            ))}
          </FormSelect>
        </Label>
        <DetailDialog
          title={w("图形范围与说明")}
          description={w("按需指定根实体和展开层数，查看图形来源。")}
          busy={loading}
        >
          <p className="plan-muted">
            {w(
              "架构展示模块；依赖展示任务与里程碑；追踪展示需求、决策、模块、任务和证据。箭头从源实体指向目标，“依赖”指向前置项。"
            )}
          </p>
          <Label>
            {w("根实体 ID")}
            {mode === "impact" ? w("（必填）") : w("（可选）")}
            <Input
              form={scopeFormId}
              value={rootInput}
              onChange={(event) => setRootInput(event.target.value)}
              placeholder={
                mode === "architecture" ? w("模块 ID") : w("实体 ID")
              }
              pattern="[A-Za-z0-9_-]{1,80}"
            />
          </Label>
          <Label>
            {w("展开层数")}
            <FormSelect
              aria-label={w("展开层数")}
              value={depth}
              onValueChange={(value) =>
                update({
                  depth: value,
                  node: null,
                  evidence: null,
                  er: null,
                })
              }
            >
              {[1, 2, 3].map((value) => (
                <Choice value={value} key={value}>
                  {value} {w("层")}
                </Choice>
              ))}
            </FormSelect>
          </Label>
          <Button
            variant="outline"
            type="submit"
            form={scopeFormId}
            disabled={loading}
          >
            {w("应用根实体")}
          </Button>
          <Label className="plan-check">
            <FormCheckbox
              checked={inactive}
              onCheckedChange={(checked) =>
                update({
                  inactive: checked === true ? "1" : null,
                  node: null,
                  evidence: null,
                  er: null,
                })
              }
            />
            {w("包含归档等无效文档")}
          </Label>
          {snapshot && (
            <p className="plan-muted">
              {w("项目序列")}
              {snapshot.project_sequence}
              {w("，读取于")} {formatWorkspaceDate(snapshot.captured_at * 1000)}
              {w("。图形来自已登记的设计和关系，未自动核对代码现状。")}
            </p>
          )}
        </DetailDialog>
        <IconAction
          label={loading ? w("正在读取") : w("刷新")}
          disabled={loading || (mode === "impact" && !root)}
          onClick={() => afterDiscard(() => setRefresh((value) => value + 1))}
          type="button"
        >
          <RefreshCw size={16} aria-hidden="true" />
        </IconAction>
      </form>
      {error && (
        <Hint error>
          {error}
          {w("。可修改根实体或刷新重试；已载入的同一筛选快照继续保留。")}
        </Hint>
      )}
      {loading && !snapshot && (
        <div role="status" className="plan-loading">
          <p>{w("正在读取图快照…")}</p>
          <div className="plan-placeholder" />
        </div>
      )}
      {mode === "impact" && !root && (
        <div className="plan-empty">
          <Network size={32} aria-hidden="true" />
          <h3>{w("选择实体查看影响范围")}</h3>
          <p>{w("在“图形范围与说明”中指定根实体，查看影响范围。")}</p>
        </div>
      )}
      {snapshot && (
        <>
          <p role="status" className="plan-muted">
            {snapshot.nodes.length} {w("个实体、")}
            {snapshot.edges.length} {w("条关系。")}
          </p>
          {Object.values(snapshot.truncated).some(Boolean) && (
            <Hint>
              {w(
                "已达到节点、关系或遍历上限，仅展示部分结构。请指定根实体缩小范围；隐藏部分不能视为不存在。"
              )}
            </Hint>
          )}
          {!snapshot.nodes.length ? (
            <div className="plan-empty">
              <Network size={32} aria-hidden="true" />
              <h3>{w("当前范围内暂无图形")}</h3>
              <p>
                {w(
                  "当前范围内还没有图形内容。可先建立对应类型的计划，再从高级工具维护实体关系。"
                )}
              </p>
              <Button variant="outline" onClick={() => onOpen("")}>
                {w("建立文档")}
              </Button>
            </div>
          ) : (
            <>
              <div className="flex flex-wrap items-end gap-2 [&_button]:h-8 [&_button]:min-h-8 [&_button]:text-xs [&_button]:sm:text-sm [&_label]:w-32">
                <Button
                  variant="outline"
                  aria-pressed={!list}
                  onClick={() => update({ display: null })}
                >
                  {w("画布")}
                </Button>
                <Button
                  variant="outline"
                  aria-pressed={list}
                  onClick={() => update({ display: "list" })}
                >
                  {w("节点与关系列表")}
                </Button>
                {!list && (
                  <>
                    <Label>
                      {w("方向")}
                      <FormSelect
                        aria-label={w("方向")}
                        value={direction}
                        onValueChange={(value) => update({ direction: value })}
                      >
                        <Choice value="LR">{w("从左到右")}</Choice>
                        <Choice value="TB">{w("从上到下")}</Choice>
                      </FormSelect>
                    </Label>
                  </>
                )}
              </div>
              {!list ? (
                <GraphCanvas
                  key={JSON.stringify([projectKey, query, direction])}
                  snapshot={snapshot}
                  selected={selectedId}
                  direction={direction}
                  projectKey={projectKey}
                  variant={JSON.stringify(query)}
                  onSelect={select}
                />
              ) : (
                <div className="plan-table-wrap">
                  <Table className="caption-top">
                    <TableCaption className="px-3 py-3 text-left">
                      {w("节点及文档修订；选择后读取引用正文")}
                    </TableCaption>
                    <TableHeader>
                      <TableRow>
                        <TableHead>{w("实体")}</TableHead>
                        <TableHead>{w("类型")}</TableHead>
                        <TableHead>{w("文档")}</TableHead>
                        <TableHead>{w("任务执行")}</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {snapshot.nodes.map((node) => (
                        <TableRow key={node.document_id}>
                          <TableCell className="align-top break-words whitespace-normal">
                            <Button
                              variant="outline"
                              aria-pressed={selectedId === node.document_id}
                              onClick={() => select(node.document_id)}
                            >
                              {node.title}（{node.document_id}）
                            </Button>
                          </TableCell>
                          <TableCell className="align-top break-words whitespace-normal">
                            {getKinds()[node.kind]}
                          </TableCell>
                          <TableCell className="align-top break-words whitespace-normal">
                            r{node.revision}
                            {w("，")}
                            {getStatuses()[node.status]}
                          </TableCell>
                          <TableCell className="align-top break-words whitespace-normal">
                            {node.task
                              ? `${getTaskStatuses()[node.task.status]}${node.task.stale ? w("（依据过期）") : ""}`
                              : "—"}
                          </TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                </div>
              )}
              {list && (
                <div className="plan-table-wrap">
                  <Table className="caption-top">
                    <TableCaption className="px-3 py-3 text-left">
                      {w("关系保留源、目标方向与自身修订")}
                    </TableCaption>
                    <TableHeader>
                      <TableRow>
                        <TableHead>{w("源")}</TableHead>
                        <TableHead>{w("关系")}</TableHead>
                        <TableHead>{w("目标")}</TableHead>
                        <TableHead>{w("修订")}</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {snapshot.edges.map((edge) => (
                        <TableRow key={edge.relation_id}>
                          <TableCell className="align-top break-words whitespace-normal">
                            <Button
                              variant="outline"
                              onClick={() => select(edge.source_id)}
                            >
                              {edge.source_id}
                            </Button>
                          </TableCell>
                          <TableCell className="align-top break-words whitespace-normal">
                            {getRelationKinds()[edge.kind]}
                          </TableCell>
                          <TableCell className="align-top break-words whitespace-normal">
                            <Button
                              variant="outline"
                              onClick={() => select(edge.target_id)}
                            >
                              {edge.target_id}
                            </Button>
                          </TableCell>
                          <TableCell className="align-top break-words whitespace-normal">
                            {edge.relation_id} / r{edge.revision}
                          </TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                  {!snapshot.edges.length && (
                    <p className="plan-muted">
                      {w("这些节点之间尚无符合筛选的活动关系。")}
                    </p>
                  )}
                </div>
              )}
            </>
          )}
          {selected && params.get("node") && (
            <section
              className="grid gap-2 rounded-md border p-3"
              aria-label={w("节点详情 · {0}", [selected.title])}
            >
              <div className="flex items-center justify-between">
                <h3 className="font-medium">{selected.title}</h3>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() =>
                    update({ node: null, evidence: null, er: null })
                  }
                >
                  {w("收起详情")}
                </Button>
              </div>
              <div className="plan-form">
                {selected.kind === "task" && (
                  <div className="plan-form">
                    <h3>{w("任务执行记录")}</h3>
                    {selected.task ? (
                      <>
                        <p>
                          {getTaskStatuses()[selected.task.status]}
                          {w("，执行 r")}
                          {selected.task.revision}
                          {w("，依据正文 r")}
                          {selected.task.document_revision}
                          {w("。")}
                          {selected.task.stale
                            ? w("执行依据已过期，请先重新核对任务。")
                            : ""}
                        </p>
                        {selected.task.blocked_reason && (
                          <p>
                            {w("阻塞原因：")}
                            {selected.task.blocked_reason}
                          </p>
                        )}
                        <p className="plan-muted">
                          {w("状态与证据由执行者登记，不代表软件已运行测试。")}
                        </p>
                        <div className="plan-row">
                          {selected.task.evidence.map((item) => (
                            <Button
                              variant="outline"
                              key={`${item.document_id}:${item.revision}`}
                              onClick={() =>
                                update({
                                  evidence: item.document_id,
                                  er: String(item.revision),
                                })
                              }
                            >
                              {w("证据")} {item.document_id} / r{item.revision}
                              {item.is_current ? "" : w("（旧版）")}
                            </Button>
                          ))}
                        </div>
                        {selected.task.evidence_truncated && (
                          <Hint>
                            {w(
                              "仅列出前 8 个证据引用，完整记录通过 task_get 读取。"
                            )}
                          </Hint>
                        )}
                      </>
                    ) : (
                      <p>{w("尚未登记执行记录。")}</p>
                    )}
                  </div>
                )}
                {evidence && (
                  <Button
                    variant="outline"
                    onClick={() => update({ evidence: null, er: null })}
                  >
                    {w("返回节点正文")}
                  </Button>
                )}
                {reader && (
                  <div className="flex gap-2">
                    <Button asChild size="sm">
                      <Link
                        to={`/projects/${projectKey}/documents/${encodeURIComponent(reader.document_id)}/revisions/${reader.revision}`}
                      >
                        {w("阅读固定修订 r")}
                        {reader.revision}
                      </Link>
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => onOpen(reader.document_id)}
                    >
                      {w("打开当前资料")}
                    </Button>
                  </div>
                )}
              </div>
            </section>
          )}
          {snapshot.nodes.length > 0 && (!params.get("node") || !selected) && (
            <p className="plan-muted">
              {w("选择一个节点，查看对应修订、设计图源与证据。")}
            </p>
          )}
        </>
      )}
    </section>
  );
}
