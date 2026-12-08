import { formatWorkspaceDate } from "@/lib/workspace-i18n";
import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { IconAction } from "./feedback";
import { RefreshCw } from "lucide-react";
import { toast } from "sonner";
import { useTableLayout } from "./TableLayout";
import TablePager from "./TablePager";
import { useCursorJump } from "./useCursorJump";
import { FormSelect, Choice } from "./controls";
import { useEffect, useRef, useState } from "react";
import { Link, useParams, useSearchParams } from "react-router";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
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
import { projectCommand } from "@/lib/desktop-api";
import { errorText, type Document } from "@/lib/plan-api";
import MarkdownContent from "./MarkdownContent";
import ProposalDiff from "./ProposalDiff";
import {
  draftList,
  saveDraft,
  removeDraft,
  type LocalDraft,
} from "@/lib/route-state";

interface Intent {
  intent_id: string;
  state: string;
  reason: string;
  risk: number;
  expires_at: number;
  principal_id: string;
  payload_hash: string;
  policy_revision: number;
  impact: {
    documents: string[];
    destructive_documents: string[];
    destructive_relations: string[];
    protected_documents: string[];
    reasons: string[];
  };
}
interface Detail {
  intent: Intent;
  request: {
    changes: { operations: { op: string; change: Record<string, unknown> }[] };
  };
  baseline: { kind: string; id: string; revision: number }[];
}
const getLabels = (): Record<string, string> => ({
  pending: w("待批准"),
  approved: w("已批准待执行"),
  consumed: w("已执行"),
  denied: w("已拒绝"),
  rejected: w("已拒绝"),
  expired: w("已过期"),
  invalidated: w("已失效"),
  ready: w("可执行"),
});

export default function OperationReviews({
  projectKey,
  onBusy,
  onDirty,
}: {
  projectKey: string;
  onBusy?: (value: boolean) => void;
  onDirty?: (value: boolean) => void;
}) {
  const w = useWorkspaceI18n();
  const { intentId } = useParams();
  const [params, setParams] = useSearchParams();
  const [items, setItems] = useState<Intent[]>([]);
  const [detail, setDetail] = useState<Detail | null>(null);
  const [error, setError] = useState("");
  const [note, setNote] = useState("");
  const [decision, setDecision] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const [epoch, setEpoch] = useState(0);
  const [next, setNext] = useState<number | null>(null);
  const [bases, setBases] = useState<Record<string, Document>>({});
  const inFlight = useRef(false);
  const draftId = useRef<string>(crypto.randomUUID());
  const draftRevision = useRef(0);
  const restoredDraft = useRef<LocalDraft<string> | null>(null);
  const [draftNotice, setDraftNotice] = useState("");
  const before = Number(params.get("before")) || null;
  const filter = params.get("state") ?? "all";
  const jump = useCursorJump<number>(
    JSON.stringify([projectKey, intentId, epoch, before, filter]),
    async (before) => {
      const result = await projectCommand<{
        items: Intent[];
        next_cursor: number | null;
      }>(projectKey, "operations", { before, limit: 50 });
      return { next: result.next_cursor, hasItems: result.items.length > 0 };
    },
    (before) => {
      const next = new URLSearchParams(params);
      if (before !== null) next.set("before", String(before));
      else next.delete("before");
      setParams(next);
    },
    busy || !!error
  );
  const layout = useTableLayout(projectKey, "operations", [
    { id: "reason", label: w("操作理由"), width: 400 },
    { id: "state", label: w("状态"), width: 160 },
    { id: "risk", label: w("风险"), width: 80 },
  ]);
  useEffect(() => {
    let live = true;
    setError("");
    setDetail(null);
    setBases({});
    setNote("");
    draftId.current = crypto.randomUUID();
    draftRevision.current = 0;
    restoredDraft.current = null;
    setDraftNotice("");
    if (intentId)
      void projectCommand<Detail>(projectKey, "operation", {
        intent_id: intentId,
      })
        .then(async (value) => {
          if (!live) return;
          setDetail(value);
          const drafts = draftList(
            localStorage,
            projectKey,
            `operation-note:${value.intent.payload_hash}`,
            (v): v is string => typeof v === "string" && v.length <= 20000
          );
          restoredDraft.current = drafts[0] ?? null;
          setNote(drafts[0]?.value ?? "");
          if (drafts.length)
            setDraftNotice(w("已恢复本机意见草稿；批准确认仍需重新操作。"));
          const documents = await Promise.all(
            value.request.changes.operations
              .filter(
                (operation) =>
                  typeof operation.change.body === "string" &&
                  Number(operation.change.expected_revision) > 0
              )
              .map(async (operation) => {
                const id = String(operation.change.document_id);
                const doc = await projectCommand<Document>(projectKey, "read", {
                  command: {
                    method: "get",
                    document_id: id,
                    revision: operation.change.expected_revision,
                  },
                });
                return [id, doc] as const;
              })
          );
          if (live) setBases(Object.fromEntries(documents));
        })
        .catch((error) => {
          if (live) setError(errorText(error));
        });
    else
      void projectCommand<{ items: Intent[]; next_cursor: number | null }>(
        projectKey,
        "operations",
        { before, limit: 50 }
      )
        .then((value) => {
          if (live) {
            setItems(value.items);
            setNext(value.next_cursor);
          }
        })
        .catch((error) => {
          if (live) setError(errorText(error));
        });
    return () => {
      live = false;
    };
  }, [projectKey, intentId, epoch, before, w]);
  async function review() {
    if (decision === null || !detail || inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    onBusy?.(true);
    setError("");
    try {
      await projectCommand(projectKey, "review_operation", {
        intent_id: detail.intent.intent_id,
        approve: decision,
        note: note.trim(),
      });
      setDecision(null);
      const object = `operation-note:${detail.intent.payload_hash}`;
      removeDraft(
        localStorage,
        projectKey,
        object,
        draftId.current,
        draftRevision.current
      );
      if (restoredDraft.current)
        removeDraft(
          localStorage,
          projectKey,
          object,
          restoredDraft.current.id,
          restoredDraft.current.revision
        );
      onDirty?.(false);
      toast.success(decision ? w("已批准本次操作") : w("已拒绝本次操作"));
      setEpoch((value) => value + 1);
    } catch (error) {
      toast.error(errorText(error));
      setDecision(null);
    } finally {
      setBusy(false);
      inFlight.current = false;
      onBusy?.(false);
    }
  }
  return (
    <div className="grid gap-3">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <div className="plan-title">
          <h1 className="text-xl font-semibold">
            {intentId ? w("操作审阅") : w("操作审批")}
          </h1>
          <Hint>{w("授权仅针对冻结的本次变更；人工任务验收独立保留。")}</Hint>
          {error && <Hint error>{error}</Hint>}
        </div>
        <div className="plan-row">
          <Button asChild variant="ghost" size="sm">
            <Link to={`/projects/${projectKey}/reviews/proposals`}>
              {w("方案审阅")}
            </Link>
          </Button>
          <IconAction
            label={w("刷新操作请求")}
            disabled={busy}
            onClick={() => setEpoch((value) => value + 1)}
          >
            <RefreshCw />
          </IconAction>
        </div>
      </header>
      {intentId ? (
        detail && (
          <>
            <div className="flex items-center gap-2">
              <Badge variant="outline">
                {getLabels()[detail.intent.state] ?? detail.intent.state}
              </Badge>
              <span className="text-sm">
                {w("风险等级")}
                {detail.intent.risk}
              </span>
              <Button asChild variant="link" size="sm">
                <Link to={`/projects/${projectKey}/reviews`}>
                  {w("返回审批列表")}
                </Link>
              </Button>
            </div>
            <h2 className="font-medium">{detail.intent.reason}</h2>
            <div className="rounded-md border p-3">
              <p className="text-sm">
                {w("风险原因：")}
                {detail.intent.impact.reasons.join("；") || w("日常可逆变更")}
              </p>
              <p className="text-muted-foreground mt-1 text-sm">
                {w("受保护资料")}
                {detail.intent.impact.protected_documents.length}{" "}
                {w("· 涉及资料")}
                {detail.intent.impact.documents.length} {w("· 有效至")}{" "}
                {formatWorkspaceDate(detail.intent.expires_at * 1000)}
              </p>
            </div>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>{w("基线对象")}</TableHead>
                  <TableHead>{w("类型")}</TableHead>
                  <TableHead>{w("修订")}</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {detail.baseline.map((row) => (
                  <TableRow key={`${row.kind}/${row.id}`}>
                    <TableCell>{row.id}</TableCell>
                    <TableCell>{row.kind}</TableCell>
                    <TableCell>r{row.revision}</TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
            {detail.request.changes.operations.map((operation, index) => (
              <section className="grid gap-2 rounded-md border p-3" key={index}>
                <h3 className="font-medium">
                  {String(
                    operation.change.title ??
                      operation.change.document_id ??
                      operation.change.relation_id ??
                      operation.op
                  )}
                </h3>
                {typeof operation.change.body === "string" &&
                  (Number(operation.change.expected_revision) === 0 ||
                  bases[String(operation.change.document_id)] ? (
                    <ProposalDiff
                      before={
                        bases[String(operation.change.document_id)]?.body ?? ""
                      }
                      after={operation.change.body}
                      disabled={busy}
                    />
                  ) : (
                    <>
                      <p className="text-muted-foreground text-sm">
                        {w("基线正文尚未读入，以下仅为候选正文。")}
                      </p>
                      <MarkdownContent body={operation.change.body} />
                    </>
                  ))}
                <pre className="text-muted-foreground overflow-auto text-xs break-all whitespace-pre-wrap">
                  {JSON.stringify(
                    {
                      ...operation.change,
                      ...(typeof operation.change.body === "string"
                        ? { body: w("（正文见上方）") }
                        : {}),
                    },
                    null,
                    2
                  )}
                </pre>
              </section>
            ))}
            <p className="text-muted-foreground text-xs break-all">
              {w("变更摘要")}
              {detail.intent.payload_hash} {w("· 策略 r")}
              {detail.intent.policy_revision} {w("· 发起者")}{" "}
              {detail.intent.principal_id}
            </p>
            {detail.intent.state === "pending" && (
              <div className="bg-background sticky bottom-0 grid gap-2 border-t py-3">
                <Label htmlFor="review-note">{w("审阅意见")}</Label>
                <Textarea
                  id="review-note"
                  value={note}
                  disabled={busy}
                  maxLength={20000}
                  onChange={(event) => {
                    setNote(event.target.value);
                    const stored = saveDraft(
                      localStorage,
                      projectKey,
                      `operation-note:${detail.intent.payload_hash}`,
                      {
                        id: draftId.current,
                        base: detail.intent.policy_revision,
                        revision: draftRevision.current + 1,
                        value: event.target.value,
                        saved: Date.now(),
                      }
                    );
                    if (stored) draftRevision.current++;
                    onDirty?.(!stored);
                    setDraftNotice(
                      stored
                        ? w("意见已保存为本机草稿，未提交。")
                        : w("意见尚未保存，请保留当前页面。")
                    );
                  }}
                />
                {draftNotice && (
                  <p role="status" className="text-xs">
                    {draftNotice}
                  </p>
                )}
                <div className="flex gap-2">
                  <Button
                    disabled={busy || !note.trim()}
                    onClick={() => setDecision(true)}
                  >
                    {w("批准本次操作")}
                  </Button>
                  <Button
                    variant="outline"
                    disabled={busy || !note.trim()}
                    onClick={() => setDecision(false)}
                  >
                    {w("拒绝操作")}
                  </Button>
                </div>
              </div>
            )}
          </>
        )
      ) : (
        <>
          <div className="plan-table-toolbar">
            <FormSelect
              aria-label={w("审批状态")}
              value={filter}
              onValueChange={(value) => {
                const next = new URLSearchParams(params);
                next.set("state", value);
                setParams(next, { replace: true });
              }}
            >
              {[
                ["all", w("全部")],
                ["pending", w("待批准")],
                ["approved", w("已批准")],
              ].map(([value, label]) => (
                <Choice key={value} value={value}>
                  {label}
                </Choice>
              ))}
            </FormSelect>
            <Hint>{w("状态筛选应用于当前加载范围。")}</Hint>
            {layout.controls}
            <TablePager
              key={JSON.stringify([projectKey, epoch, before, filter])}
              jump={jump}
              previousLabel={w("最新请求")}
              previousDisabled={!before}
              nextDisabled={!next}
              previous={() => {
                const query = new URLSearchParams(params);
                query.delete("before");
                setParams(query);
              }}
              next={() => {
                const query = new URLSearchParams(params);
                query.set("before", String(next));
                setParams(query);
              }}
            />
          </div>
          <Table style={layout.style}>
            {layout.colgroup}
            <TableHeader>
              <TableRow>
                <TableHead>{w("操作理由")}</TableHead>
                <TableHead>{w("状态")}</TableHead>
                <TableHead>{w("风险")}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {items
                .filter((item) => filter === "all" || item.state === filter)
                .map((item) => (
                  <TableRow key={item.intent_id}>
                    <TableCell>
                      <Button variant="link" asChild className="h-auto p-0">
                        <Link
                          to={`/projects/${projectKey}/reviews/operations/${item.intent_id}`}
                        >
                          {item.reason}
                        </Link>
                      </Button>
                    </TableCell>
                    <TableCell>
                      {getLabels()[item.state] ?? item.state}
                    </TableCell>
                    <TableCell>{item.risk}</TableCell>
                  </TableRow>
                ))}
              {!items.length && (
                <TableRow>
                  <TableCell
                    colSpan={3}
                    className="text-muted-foreground h-32 text-center"
                  >
                    {w("暂无操作请求")}
                  </TableCell>
                </TableRow>
              )}
            </TableBody>
          </Table>
        </>
      )}
      <AlertDialog
        open={decision !== null}
        onOpenChange={(open) => {
          if (!busy && !open) setDecision(null);
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {decision ? w("批准本次冻结变更？") : w("拒绝此操作？")}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {decision
                ? w(
                    "授权有效 15 分钟。Agent 执行时仍须通过权限与基线复核；页面恢复不会执行变更。"
                  )
                : w("Agent 需要准备新的操作后重新申请。")}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={busy}>
              {w("返回审阅")}
            </AlertDialogCancel>
            <AlertDialogAction
              disabled={busy}
              onClick={(event) => {
                event.preventDefault();
                void review();
              }}
            >
              {busy
                ? w("正在保存…")
                : decision
                  ? w("批准本次操作")
                  : w("拒绝操作")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
