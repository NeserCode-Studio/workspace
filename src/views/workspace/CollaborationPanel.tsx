import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint, IconAction } from "./feedback";
import {
  ArrowDown,
  ArrowRight,
  CircleAlert,
  CircleCheck,
  CircleHelp,
  Clock3,
  RefreshCw,
} from "lucide-react";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import {
  errorText,
  scoped,
  type Handoff,
  type HandoffPage,
  type ProposalPage,
  type Reference,
} from "@/lib/plan-api";
import { DetailHoverCard, SearchCombobox } from "./controls";
import MarkdownContent from "./MarkdownContent";
import ProposalReview from "./ProposalReview";
import RevisionDialog from "./RevisionDialog";
import useOperation from "./useOperation";

const ignore = () => {};
const direct = (action: () => void) => action();

export default function CollaborationPanel({
  session,
  refreshKey,
  onBusy = ignore,
  onDirty = ignore,
  guard = direct,
  onOpenDocument,
}: {
  session: string;
  refreshKey: number;
  onBusy?: (busy: boolean) => void;
  onDirty?: (dirty: boolean) => void;
  guard?: (action: () => void) => void;
  onOpenDocument?: (id: string) => void;
}) {
  const w = useWorkspaceI18n();
  const [pending, setPending] = useState<ProposalPage | null>(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const [proposalId, setProposalId] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setLoading(true);
    setError("");
    void scoped<ProposalPage>(session, "proposal_list", {
      filter: { status: "pending", limit: 5 },
    })
      .then((proposals) => {
        if (live) {
          setPending(proposals);
        }
      })
      .catch((cause) => {
        if (live) {
          setError(errorText(cause));
          setPending(null);
        }
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [session, refreshKey, refresh]);
  useEffect(() => {
    if (typeof window === "undefined") return;
    const update = () => {
      if (proposalId === null) setRefresh((value) => value + 1);
    };
    window.addEventListener("focus", update);
    return () => window.removeEventListener("focus", update);
  }, [proposalId]);
  return (
    <>
      <section className="flex min-w-0 flex-col gap-4">
        <DeliveryHistory
          key={session}
          session={session}
          refreshKey={`${refreshKey}:${refresh}`}
          onBusy={onBusy}
          onProposal={setProposalId}
          onOpenDocument={onOpenDocument}
        />
        <div className="plan-row plan-spread">
          <h4 className="m-0">{w("待审方案")}</h4>
          {error && <Hint error>{error}</Hint>}
          <div className="plan-row">
            <IconAction
              label={w("刷新待审方案")}
              disabled={loading}
              onClick={() => setRefresh((value) => value + 1)}
            >
              <RefreshCw />
            </IconAction>
            <Button
              size="sm"
              variant="outline"
              onClick={() => setProposalId("")}
            >
              {w("全部方案")}
            </Button>
          </div>
        </div>
        {loading && !pending && <p role="status">{w("正在读取待审方案…")}</p>}
        {pending?.items.length ? (
          <ul className="plan-plain-list">
            {pending.items.map((item) => (
              <li key={item.proposal_id} className="plan-row plan-spread">
                <span className="min-w-0 truncate">{item.title}</span>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => setProposalId(item.proposal_id)}
                >
                  {w("审阅")}
                </Button>
              </li>
            ))}
          </ul>
        ) : !loading && !error ? (
          <p className="plan-muted py-3 text-center">{w("暂无待审方案。")}</p>
        ) : null}
        {pending?.has_more && (
          <p className="plan-muted">
            {w("仅展示最近 5 项，其他方案可在“全部方案”中查看。")}
          </p>
        )}
      </section>
      {proposalId !== null && (
        <ProposalReview
          key={proposalId}
          session={session}
          initialId={proposalId}
          onBusy={onBusy}
          onDirty={onDirty}
          guard={guard}
          onClose={() => setProposalId(null)}
          onChanged={() => setRefresh((value) => value + 1)}
        />
      )}
    </>
  );
}

export function DeliveryHistory({
  session,
  refreshKey,
  onProposal,
  onBusy,
  onOpenDocument,
}: {
  session: string;
  refreshKey: string;
  onProposal: (id: string) => void;
  onBusy: (busy: boolean) => void;
  onOpenDocument?: (id: string) => void;
}) {
  const w = useWorkspaceI18n();
  const [page, setPage] = useState<HandoffPage | null>(null);
  const [selected, setSelected] = useState("");
  const [loaded, setLoaded] = useState<{
    selected: string;
    value: Handoff | null;
  }>({ selected: "", value: null });
  const value = loaded.selected === selected ? loaded.value : null;
  const [reference, setReference] = useState<Reference | null>(null);
  const [error, setError] = useState("");
  const [historyError, setHistoryError] = useState("");
  const [refresh, setRefresh] = useState(0);
  const [loading, setLoading] = useState(false);
  const op = useOperation(onBusy);
  useEffect(() => {
    let live = true;
    setHistoryError("");
    void scoped<HandoffPage>(session, "handoff_list", {
      before_sequence: null,
      limit: 20,
    })
      .then((result) => {
        if (live) setPage(result);
      })
      .catch((cause) => {
        if (live) setHistoryError(errorText(cause));
      });
    return () => {
      live = false;
    };
  }, [session, refresh, refreshKey]);
  useEffect(() => {
    let live = true;
    setError("");
    setLoading(true);
    void scoped<Handoff | null>(session, "handoff_get", {
      handoff_id: selected || null,
    })
      .then((result) => {
        if (live) setLoaded({ selected, value: result });
      })
      .catch((cause) => {
        if (live) {
          setLoaded({ selected, value: null });
          setError(errorText(cause));
        }
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [session, selected, refresh, refreshKey]);
  const items = [
    ...(value &&
    !page?.items.some((item) => item.handoff_id === value.handoff.handoff_id)
      ? [
          {
            handoff_id: value.handoff.handoff_id,
            summary: value.handoff.summary,
            project_sequence: value.project_sequence,
          },
        ]
      : []),
    ...(page?.items ?? []),
  ];
  return (
    <>
      <section
        className="grid min-w-0 gap-3"
        aria-label={w("交付与历史")}
        aria-busy={loading || op.busy}
      >
        <div className="flex flex-wrap items-center gap-1.5">
          <h3 className="mr-auto font-medium">{w("交付与历史")}</h3>
          <SearchCombobox
            className="w-52 max-w-full"
            label={w("选择交付")}
            value={selected || value?.handoff.handoff_id || ""}
            placeholder={w("选择交付记录")}
            disabled={op.busy || loading}
            groups={[
              {
                label: w("交付历史"),
                items: items.map((item) => ({
                  value: item.handoff_id,
                  label: item.summary.slice(0, 80),
                  detail: w("记录 {0}", [item.project_sequence]),
                  keywords: [item.handoff_id, item.summary],
                })),
              },
            ]}
            onValueChange={setSelected}
          />
          <IconAction
            label={w("刷新交付历史")}
            disabled={op.busy || loading}
            onClick={() => setRefresh((n) => n + 1)}
          >
            <RefreshCw />
          </IconAction>
          {page?.has_more && (
            <IconAction
              label={w("载入更早交付")}
              disabled={op.busy}
              onClick={() =>
                void op.run(async () => {
                  const next = await scoped<HandoffPage>(
                    session,
                    "handoff_list",
                    { before_sequence: page.next_before_sequence, limit: 20 }
                  );
                  setPage({ ...next, items: [...page.items, ...next.items] });
                })
              }
            >
              <ArrowDown />
            </IconAction>
          )}
        </div>
        {loading && !value && <p role="status">{w("正在读取交付…")}</p>}
        {(error || historyError || op.error) && (
          <Hint error>{error || historyError || op.error}</Hint>
        )}
        {value && (
          <>
            <div className="bg-muted/40 grid gap-1 rounded-md px-3 py-2">
              <div className="flex flex-wrap items-center gap-1.5 text-xs">
                <span className="text-muted-foreground tabular-nums">
                  {w("交付 #")}
                  {value.project_sequence}
                </span>
                {!!value.handoff.blockers.length && (
                  <Badge variant="secondary">
                    {value.handoff.blockers.length} {w("项阻塞")}
                  </Badge>
                )}
                {!!value.handoff.unverified.length && (
                  <Badge variant="secondary">
                    {value.handoff.unverified.length} {w("项未验证")}
                  </Badge>
                )}
                {value.sequence_changed && (
                  <Hint>
                    {w("此记录保存后项目已有变化，引用仍指向当时版本。")}
                  </Hint>
                )}
                {value.stale_references.length > 0 && (
                  <Hint>
                    {w("相关内容已有新版本：")}
                    {value.stale_references.join("、")}
                  </Hint>
                )}
              </div>
              <MarkdownContent body={value.handoff.summary} />
            </div>
            <div className="grid items-start gap-x-5 gap-y-3 sm:grid-cols-2">
              {(
                [
                  ["completed", w("已完成"), CircleCheck],
                  ["next_steps", w("下一步"), ArrowRight],
                  ["remaining", w("待处理"), Clock3],
                  ["blockers", w("阻塞"), CircleAlert],
                  ["unverified", w("未验证"), CircleHelp],
                ] as const
              ).map(
                ([key, label, Icon]) =>
                  value.handoff[key].length > 0 && (
                    <section className="min-w-0 space-y-1.5" key={key}>
                      <h4 className="text-muted-foreground m-0 flex items-center gap-1.5 text-xs font-medium">
                        <Icon className="size-3.5" aria-hidden="true" />
                        {label}
                        <span className="tabular-nums">
                          {value.handoff[key].length}
                        </span>
                      </h4>
                      <ul className="marker:text-muted-foreground list-disc space-y-1 pl-5 text-sm">
                        {value.handoff[key].map((item, index) => (
                          <li key={index}>
                            <MarkdownContent body={item} />
                          </li>
                        ))}
                      </ul>
                    </section>
                  )
              )}
            </div>
            {!!value.changes?.proposals.length && (
              <div className="plan-row">
                <span>{w("相关方案")}</span>
                {value.changes.proposals.map((item) => (
                  <Button
                    size="sm"
                    variant="outline"
                    key={item.proposal_id}
                    onClick={() => onProposal(item.proposal_id)}
                  >
                    {item.title ?? item.proposal_id}
                  </Button>
                ))}
              </div>
            )}
            {!!value.changes?.documents.length && (
              <div className="plan-row">
                <span>{w("本轮修改")}</span>
                {value.changes.documents.map((item) => (
                  <Button
                    size="sm"
                    variant="outline"
                    key={`${item.document_id}-${item.revision}`}
                    onClick={() => setReference(item)}
                  >
                    {item.title ?? item.document_id} r{item.revision}
                  </Button>
                ))}
              </div>
            )}
            {(value.handoff.tasks.length > 0 ||
              value.handoff.evidence.length > 0) && (
              <div className="plan-row">
                <span>{w("任务与证据")}</span>
                {[
                  ...value.handoff.tasks.map((item) => ({
                    document_id: item.task_id,
                    task_revision: item.revision,
                  })),
                  ...value.handoff.evidence,
                ].map((item, index) =>
                  "revision" in item ? (
                    <Button
                      size="sm"
                      variant="outline"
                      key={index}
                      onClick={() => setReference(item)}
                    >
                      {item.document_id} r{item.revision}
                    </Button>
                  ) : (
                    <span key={index} className="plan-muted">
                      {item.document_id} {w("· 执行版本")}
                      {item.task_revision}
                    </span>
                  )
                )}
              </div>
            )}
            <DetailHoverCard
              title={w("记录来源")}
              description={w("来源信息用于追溯，不构成执行证明或授权。")}
            >
              <p className="plan-break">
                {w("记录 ID：")}
                {value.handoff.handoff_id}
              </p>
              <p>
                {w("调用方：")}
                {value.actor}
              </p>
              <p>
                {w("代码基线：")}
                {value.code_baseline}
              </p>
            </DetailHoverCard>
          </>
        )}
        {!loading && !error && !value && (
          <p className="plan-muted py-6 text-center">
            {w("尚无交付记录。保存交接后会显示结果与下一步。")}
          </p>
        )}
      </section>
      <RevisionDialog
        session={session}
        reference={reference}
        onClose={() => setReference(null)}
        onEdit={(id) => {
          setReference(null);
          onOpenDocument?.(id);
        }}
      />
    </>
  );
}
