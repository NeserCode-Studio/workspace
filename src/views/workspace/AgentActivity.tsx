import { formatWorkspaceDate } from "@/lib/workspace-i18n";
import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint, IconAction } from "./feedback";
import { useEffect, useState } from "react";
import { Bot, RefreshCw, ChevronLeft, ChevronRight } from "lucide-react";
import { ScrollArea } from "@/components/ui/scroll-area";
import {
  errorText,
  scoped,
  type AgentConnectionPage,
  type AgentOperationPage,
} from "@/lib/plan-api";
import {
  DetailHoverCard,
  FormCheckbox,
  FormSelect,
  SearchCombobox,
} from "./controls";
import { Label } from "@/components/ui/label";
import { useViewQuery } from "./useViewQuery";
import { useNavigate, useParams } from "react-router";

const getStates = (): Record<string, string> => ({
  connecting: w("连接中"),
  connected: w("已连接"),
  closed: w("已断开"),
  connection_failed: w("连接失败"),
  unknown: w("状态未知"),
  running: w("执行中"),
  success: w("成功"),
  failed: w("失败"),
  denied: w("已拒绝"),
});
const getMethods = (): Record<string, string> => ({
  project_bootstrap: w("读取项目入口"),
  knowledge_get: w("读取计划"),
  knowledge_search: w("搜索计划"),
  context_get: w("获取任务上下文"),
  changes_apply: w("提交变更批次"),
  task_list: w("读取任务列表"),
  task_get: w("读取任务"),
  revision_diff: w("比较修订"),
  handoff_record: w("保存交付"),
  handoff_get: w("读取交付"),
  handoff_list: w("读取交付列表"),
  agent_instructions: w("读取协作指令"),
  agent_guide: w("读取能力文档"),
  annotation_list: w("读取批注列表"),
  annotation_get: w("读取批注"),
  proposal_list: w("读取提案列表"),
  proposal_get: w("读取提案"),
  knowledge_chunk: w("补读计划片段"),
  index_status: w("读取索引状态"),
  index_run: w("处理索引"),
  graph_read: w("读取项目图形"),
  "resources/read": w("读取引用资源"),
  "resources/list": w("发现资源"),
  "tools/list": w("发现工具"),
  unknown_tool: w("未知工具调用"),
});
const getCategories = (): Record<string, string> => ({
  read: w("读取"),
  write: w("写入"),
  discovery: w("发现"),
});
const getPermissions = (): Record<string, string> => ({
  document: w("计划"),
  task: w("任务"),
  relation: w("关系"),
  annotation: w("批注"),
  proposal: w("提案"),
  handoff: w("交付"),
  index: w("索引"),
});
const date = (value: number) => formatWorkspaceDate(value * 1000);
function targetLabel(target: Record<string, string | number>) {
  const identifier =
    target.document_id ??
    target.task_id ??
    target.proposal_id ??
    target.thread_id ??
    target.handoff_id ??
    target.relation_id ??
    target.chunk_id;
  return [
    identifier,
    target.revision !== undefined ? `r${target.revision}` : undefined,
    target.expected_revision !== undefined
      ? w("基于 r{0}", [target.expected_revision])
      : undefined,
  ]
    .filter((value) => value !== undefined)
    .join(" · ");
}

export default function AgentActivity({ session }: { session: string }) {
  const w = useWorkspaceI18n();
  const { projectKey, activityId } = useParams();
  const navigate = useNavigate();
  const [connections, setConnections] = useState<AgentConnectionPage | null>(
    null
  );
  const [params, update] = useViewQuery();
  const selected = activityId ?? params.get("connection") ?? "";
  const setSelected = (value: string) => {
    if (projectKey)
      navigate(
        `/projects/${projectKey}/activity/${encodeURIComponent(value)}?${params}`
      );
    else update({ connection: value });
  };
  const [operations, setOperations] = useState<AgentOperationPage | null>(null);
  const cursor = (name: string) => {
    const value = Number(params.get(name));
    return Number.isSafeInteger(value) && value > 0 ? value : null;
  };
  const before = cursor("before");
  const sessionBefore = cursor("sessionsBefore");
  const kind = ["read", "write", "discovery"].includes(params.get("kind") ?? "")
    ? params.get("kind")!
    : "all";
  const failures = params.get("failures") === "1";
  const setBefore = (value: number | null) =>
    update({ before: value === null ? null : String(value) });
  const setSessionBefore = (value: number | null) =>
    update({
      sessionsBefore: value === null ? null : String(value),
      connection: null,
      before: null,
    });
  const setKind = (value: string) => update({ kind: value });
  const setFailures = (value: boolean) =>
    update({ failures: value ? "1" : "0" });
  const [refresh, setRefresh] = useState(0);
  const [loading, setLoading] = useState(false);
  const [operationsBusy, setOperationsBusy] = useState(false);
  const [error, setError] = useState("");
  const [operationError, setOperationError] = useState("");
  const [history, setHistory] = useState<(number | null)[]>([]);
  const [sessionHistory, setSessionHistory] = useState<(number | null)[]>([]);
  useEffect(() => {
    let live = true;
    setLoading(true);
    setError("");
    void scoped<AgentConnectionPage>(session, "agent_sessions", {
      before: sessionBefore,
      limit: 30,
    })
      .then((page) => {
        if (!live) return;
        setConnections(page);
        update((current) => ({
          connection:
            current.get("connection") || page.items[0]?.session_id || null,
        }));
      })
      .catch((e) => {
        if (live) setError(errorText(e));
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [session, sessionBefore, refresh, update]);
  useEffect(() => {
    let live = true;
    setOperations(null);
    setOperationError("");
    if (!selected) {
      setOperationsBusy(false);
      return;
    }
    setOperationsBusy(true);
    void scoped<AgentOperationPage>(session, "agent_operations", {
      agent_session: selected,
      before,
      kind: kind === "all" ? null : kind,
      failures_only: failures,
      limit: 40,
    })
      .then((page) => {
        if (live) setOperations(page);
      })
      .catch((e) => {
        if (live) setOperationError(errorText(e));
      })
      .finally(() => {
        if (live) setOperationsBusy(false);
      });
    return () => {
      live = false;
    };
  }, [session, selected, before, kind, failures, refresh]);
  const current = connections?.items.find(
    (item) => item.session_id === selected
  );
  const busy = loading || operationsBusy;
  function resetOperations() {
    setBefore(null);
    setHistory([]);
  }
  return (
    <section className="plan-section gap-2 sm:gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2">
          <Bot size={18} aria-hidden="true" />
          <h2>{w("Agent 活动")}</h2>
          {error && <Hint error>{error}</Hint>}
          {connections && (
            <span className="text-muted-foreground text-xs">
              {connections.active_count} {w("个近期连接")}
            </span>
          )}
        </div>
        <div className="flex items-center gap-1.5">
          <DetailHoverCard
            title={w("记录说明")}
            description={w("连接与操作记录独立于计划修订。")}
          >
            <p>
              {w(
                "从启用此功能后的连接开始记录。客户端名称和版本由对端自报，不能作为认证身份。"
              )}
            </p>
            <p>
              {w(
                "心跳超过 45 秒显示状态未知；异常退出时无法确定准确断连时间。在途操作结果未知时，先核对当前计划与交付再重试。"
              )}
            </p>
            <p>
              {w(
                "只保存方法、对象引用、结果和耗时，不保存正文、搜索词、批注、密钥或原始参数。记录不是不可篡改的安全审计。"
              )}
            </p>
          </DetailHoverCard>
          <IconAction
            label={w("刷新")}
            disabled={busy}
            onClick={() => setRefresh((n) => n + 1)}
          >
            <RefreshCw size={14} aria-hidden="true" />
          </IconAction>
        </div>
      </div>
      {loading && (
        <p role="status" className="text-muted-foreground text-sm">
          {w("正在读取连接记录…")}
        </p>
      )}
      {connections && !connections.items.length && !loading && !error && (
        <div className="plan-empty py-10">
          <Bot size={28} aria-hidden="true" />
          <h3>{w("还没有 Agent 连接记录")}</h3>
          <p>
            {w("使用支持此功能的 plan-mcp 重新连接项目后，记录会显示在这里。")}
          </p>
        </div>
      )}
      {!!connections?.items.length && (
        <>
          <div className="flex flex-wrap items-end gap-2">
            <div className="min-w-0 basis-full space-y-1 sm:w-96 sm:basis-auto">
              <span className="text-muted-foreground text-xs">
                {w("连接会话")}
              </span>
              <SearchCombobox
                value={selected}
                label={w("连接会话")}
                placeholder={w("选择连接")}
                searchPlaceholder={w("搜索客户端、会话或时间…")}
                disabled={busy}
                onValueChange={(value) => {
                  resetOperations();
                  setSelected(value);
                }}
                groups={[
                  {
                    label: w("最近连接"),
                    items: connections.items.map((item) => ({
                      value: item.session_id,
                      label: `${item.client_name || w("未识别客户端")} · ${date(item.started_at)}`,
                      detail: w("{0} · {1} 次操作", [
                        getStates()[item.state],
                        item.operation_count,
                      ]),
                      keywords: [item.session_id, item.client_version ?? ""],
                    })),
                  },
                ]}
              />
            </div>
            <div className="flex gap-1">
              <IconAction
                label={w("较新连接")}
                disabled={busy || !sessionHistory.length}
                onClick={() => {
                  setSessionBefore(sessionHistory.at(-1) ?? null);
                  setSessionHistory((rows) => rows.slice(0, -1));
                  resetOperations();
                }}
              >
                <ChevronLeft />
              </IconAction>
              <IconAction
                label={w("更早连接")}
                disabled={busy || !connections.next_before}
                onClick={() => {
                  setSessionHistory((rows) => [...rows, sessionBefore]);
                  setSessionBefore(connections.next_before);
                  resetOperations();
                }}
              >
                <ChevronRight />
              </IconAction>
            </div>
          </div>
          {current && (
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-md border px-2.5 py-2 text-xs">
              <strong>{getStates()[current.state]}</strong>
              <span className="break-all">
                {current.client_name || w("未识别客户端")}{" "}
                {current.client_version}
              </span>
              <span>
                {current.operation_count} {w("次操作 ·")}
                {current.failure_count} {w("次失败或拒绝")}
              </span>
              <span className="text-muted-foreground">
                {w("最后活动")}
                {date(current.last_seen_at)}
              </span>
              <DetailHoverCard
                title={w("连接详情")}
                description={w("自报客户端信息与服务端启动范围。")}
              >
                <dl className="space-y-1 text-xs [&_dd]:break-all">
                  <div>
                    <dt>{w("会话")}</dt>
                    <dd>{current.session_id}</dd>
                  </div>
                  <div>
                    <dt>{w("服务进程")}</dt>
                    <dd>{current.process_id}</dd>
                  </div>
                  <div>
                    <dt>{w("连接开始")}</dt>
                    <dd>{date(current.started_at)}</dd>
                  </div>
                  <div>
                    <dt>{w("连接结束")}</dt>
                    <dd>
                      {current.ended_at
                        ? date(current.ended_at)
                        : w("尚未确认结束")}
                    </dd>
                  </div>
                  <div>
                    <dt>{w("允许写入")}</dt>
                    <dd>
                      {current.policy.allowed_operations
                        ?.map((key) => getPermissions()[key] || key)
                        .join("、") || w("只读")}
                    </dd>
                  </div>
                </dl>
              </DetailHoverCard>
            </div>
          )}
          <div className="plan-table-toolbar border-b pb-2">
            <div className="mr-auto flex min-w-0 items-center gap-2">
              <Label className="flex-row items-center gap-2 text-xs">
                {w("类型")}
                <FormSelect
                  aria-label={w("操作类型")}
                  className="h-8 w-28"
                  value={kind}
                  disabled={busy}
                  onValueChange={(value) => {
                    setKind(value);
                    resetOperations();
                  }}
                >
                  <option value="all">{w("全部操作")}</option>
                  <option value="read">{w("读取")}</option>
                  <option value="write">{w("写入")}</option>
                  <option value="discovery">{w("能力发现")}</option>
                </FormSelect>
              </Label>
              <Label className="plan-check text-xs">
                <FormCheckbox
                  checked={failures}
                  disabled={busy}
                  onCheckedChange={(checked) => {
                    setFailures(checked === true);
                    resetOperations();
                  }}
                />
                {w("仅异常")}
              </Label>
            </div>
            <div className="flex gap-1">
              <IconAction
                label={w("较新操作")}
                disabled={busy || !history.length}
                onClick={() => {
                  setBefore(history.at(-1) ?? null);
                  setHistory((rows) => rows.slice(0, -1));
                }}
              >
                <ChevronLeft />
              </IconAction>
              <IconAction
                label={w("更早操作")}
                disabled={busy || !operations?.next_before}
                onClick={() => {
                  setHistory((rows) => [...rows, before]);
                  setBefore(operations!.next_before);
                }}
              >
                <ChevronRight />
              </IconAction>
            </div>
          </div>
          {operationError && <Hint error>{operationError}</Hint>}
          {operationsBusy && (
            <p role="status" className="text-muted-foreground text-sm">
              {w("正在读取操作…")}
            </p>
          )}
          <ScrollArea
            className={
              operations?.items.length
                ? "h-[min(58dvh,36rem)] min-h-40 rounded-md border"
                : "h-40 rounded-md border"
            }
            aria-label={w("Agent 操作记录")}
          >
            {operations?.items.length === 0 && (
              <p className="text-muted-foreground flex min-h-36 items-center justify-center px-3 py-8 text-center text-sm">
                {failures
                  ? w("此范围没有异常操作。")
                  : w("此范围还没有操作记录。")}
              </p>
            )}
            <ol className="divide-y">
              {operations?.items.map((item) => (
                <li
                  key={item.id}
                  className={`grid min-w-0 gap-1 px-2.5 py-2 sm:grid-cols-[8.5rem_minmax(0,1fr)_auto] sm:items-start sm:gap-3 ${["failed", "denied", "unknown"].includes(item.outcome) ? "bg-destructive/5" : ""}`}
                >
                  <time className="text-muted-foreground text-xs tabular-nums">
                    {date(item.started_at)}
                  </time>
                  <div className="min-w-0 space-y-1">
                    <div className="flex flex-wrap items-center gap-2 text-sm">
                      <span>{getMethods()[item.method] ?? w("协议调用")}</span>
                      <span className="text-muted-foreground text-xs">
                        {getCategories()[item.kind]}
                      </span>
                    </div>
                    {!!item.targets.length && (
                      <p className="text-muted-foreground text-xs break-all">
                        {item.targets.map(targetLabel).join("；")}
                      </p>
                    )}
                    {item.project_sequence !== null &&
                      item.kind === "write" && (
                        <p className="text-muted-foreground text-xs">
                          {w("回执项目序列")}
                          {item.project_sequence}
                        </p>
                      )}
                    {item.error_code && (
                      <p className="text-destructive text-xs break-all">
                        {item.error_code}
                      </p>
                    )}
                    {item.outcome === "unknown" && (
                      <p className="text-muted-foreground text-xs">
                        {w("未收到最终记录，请先核对库内状态。")}
                      </p>
                    )}
                  </div>
                  <div className="flex items-center gap-2 text-xs sm:justify-end">
                    <span
                      className={
                        item.outcome === "failed" || item.outcome === "denied"
                          ? "text-destructive"
                          : "text-muted-foreground"
                      }
                    >
                      {item.outcome === "unknown"
                        ? w("结果未知")
                        : getStates()[item.outcome]}
                    </span>
                    {item.duration_ms !== null && (
                      <span className="text-muted-foreground tabular-nums">
                        {item.duration_ms} ms
                      </span>
                    )}
                    <DetailHoverCard
                      title={w("详情")}
                      description={w(
                        "仅记录操作元数据，不包含请求或响应正文。"
                      )}
                    >
                      <p className="text-xs break-all">
                        {w("协议方法：")}
                        {item.method}
                      </p>
                      <p className="text-xs">
                        {w("记录 #")}
                        {item.id}
                      </p>
                      {item.project_sequence !== null && (
                        <p className="text-xs">
                          {w("响应序列：")}
                          {item.project_sequence}
                        </p>
                      )}
                      <p className="text-xs">
                        {w(
                          "成功表示服务端操作返回成功；传输中断时不保证客户端已收到响应。"
                        )}
                      </p>
                    </DetailHoverCard>
                  </div>
                </li>
              ))}
            </ol>
          </ScrollArea>
          <Hint>
            {w(
              "按需刷新；未确认的连接与操作不会被推断为成功。计划实际变更请同时查看变更记录和交付。"
            )}
          </Hint>
        </>
      )}
    </section>
  );
}
