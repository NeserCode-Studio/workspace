import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { Button } from "@/components/ui/button";
import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  errorText,
  scoped,
  getStatuses,
  type Diff,
  type Document,
} from "@/lib/plan-api";
import MermaidPreview from "./MermaidPreview";
import MarkdownContent from "./MarkdownContent";
import { ActionDialog, DetailDialog } from "./controls";
import Annotations from "./Annotations";
import useAnnotationReader from "./useAnnotationReader";
import ReadingLayout from "./ReadingLayout";
import { useReadingMemory } from "./useReadingMemory";

interface Props {
  session: string;
  id: string;
  revision: number;
  onEdit: (id: string) => void;
  onCompare?: (from: number, to: number) => void;
  projectKey?: string;
  actionsContainer?: HTMLElement | null;
  review?: {
    onBusy: (busy: boolean) => void;
    onDirty: (dirty: boolean) => void;
    guard: (action: () => void) => void;
  };
}

export default function RevisionReader({
  session,
  id,
  revision,
  onEdit,
  onCompare,
  projectKey,
  actionsContainer,
  review,
}: Props) {
  const w = useWorkspaceI18n();
  const [document, setDocument] = useState<Document | null>(null);
  const [error, setError] = useState("");
  const [refresh, setRefresh] = useState(0);
  const [loading, setLoading] = useState(true);
  const [comparison, setComparison] = useState(0);
  const [diff, setDiff] = useState<Diff | null>(null);
  const [diffError, setDiffError] = useState("");
  const [comparing, setComparing] = useState(false);
  const [diffOpen, setDiffOpen] = useState(false);
  const [annotationBusy, setAnnotationBusy] = useState(false);
  const busyRef = useRef(false);
  const [annotationEpoch, setAnnotationEpoch] = useState(0);
  const reader = useRef<HTMLDivElement>(null);
  useReadingMemory(
    projectKey ?? session,
    `${id}:${revision}`,
    !!document && !loading,
    reader
  );
  const annotations = useAnnotationReader(
    JSON.stringify([session, id, revision])
  );
  const onReviewBusy = review?.onBusy;
  const reportBusy = useCallback(
    (value: boolean) => {
      busyRef.current = value;
      setAnnotationBusy(value);
      onReviewBusy?.(value);
    },
    [onReviewBusy]
  );
  function afterDiscard(action: () => void) {
    if (busyRef.current || comparing) return;
    const proceed = () => {
      setAnnotationEpoch((value) => value + 1);
      review?.onDirty(false);
      action();
    };
    if (review) review.guard(proceed);
    else proceed();
  }
  useEffect(() => {
    let live = true;
    setLoading(true);
    setError("");
    setDocument(null);
    setComparison(0);
    setDiffOpen(false);
    setDiff(null);
    setComparing(false);
    setDiffError("");
    void scoped<Document>(session, "get", { document_id: id, revision })
      .then((value) => {
        if (live) setDocument(value);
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
  }, [session, id, revision, refresh]);
  useEffect(() => {
    if (!comparison || !document) return;
    let live = true;
    setComparing(true);
    setDiffError("");
    setDiff(null);
    void scoped<Diff>(session, "diff", {
      document_id: id,
      before: revision,
      after: document.current_revision,
    })
      .then((value) => {
        if (live) setDiff(value);
      })
      .catch((error) => {
        if (live) setDiffError(errorText(error));
      })
      .finally(() => {
        if (live) setComparing(false);
      });
    return () => {
      live = false;
    };
  }, [comparison, document, session, id, revision]);
  if (loading)
    return (
      <div className="plan-loading" role="status">
        <p>
          {w("正在读取 r")}
          {revision}…
        </p>
        <div className="plan-placeholder" />
      </div>
    );
  if (error || !document)
    return (
      <div className="plan-form">
        <Hint error>{error || w("未找到引用正文。")}</Hint>
        <Button
          variant="outline"
          onClick={() => afterDiscard(() => setRefresh((value) => value + 1))}
        >
          {w("重新读取此引用")}
        </Button>
      </div>
    );
  const actions = (
    <div className="plan-reader-actions plan-form">
      <div className="plan-row plan-spread">
        <h3>{document.title}</h3>
        <Button
          size="sm"
          variant="outline"
          disabled={annotationBusy || comparing}
          onClick={() => afterDiscard(() => onEdit(id))}
        >
          {w("打开当前计划")}
        </Button>
      </div>
      <p>
        {id} / r{revision}
        {w("，文档")}
        {getStatuses()[document.status]}
        {w("。")}
        {document.is_current
          ? w("读取时为当前正文。")
          : w("历史正文；读取时当前版本为 r{0}。", [document.current_revision])}
      </p>
      <p className="plan-muted">
        {w("此处按所选引用读取，后续变化不会替换已显示的正文。")}
      </p>
      <DetailDialog
        title={w("查看正文中的设计图")}
        description={w("检查此修订中的 Mermaid 图源并手动预览。")}
        busy={annotationBusy}
      >
        <MermaidPreview
          body={document.body}
          label={w("已保存正文 r{0}{1}", [
            revision,
            document.is_current ? "" : w("（历史）"),
          ])}
        />
      </DetailDialog>
      <div className="plan-row">
        {review && (
          <Annotations
            key={annotationEpoch}
            session={session}
            source={document}
            reader={reader}
            controller={annotations.controller}
            onThreadsChange={annotations.setThreads}
            disabled={comparing}
            canCreate={document.is_current}
            onBusy={reportBusy}
            onDirty={review.onDirty}
            guard={review.guard}
          />
        )}
        <Button
          size="sm"
          variant="outline"
          disabled={annotationBusy || comparing}
          onClick={() => afterDiscard(() => setRefresh((value) => value + 1))}
        >
          {w("核对此引用的当前状态")}
        </Button>
        {!document.is_current && (
          <Button
            variant="outline"
            size="sm"
            disabled={comparing || annotationBusy}
            onClick={() => {
              if (onCompare) {
                afterDiscard(() =>
                  onCompare(revision, document.current_revision)
                );
                return;
              }
              setDiffOpen(true);
              setComparison((value) => value + 1);
            }}
          >
            {comparing
              ? w("正在比较…")
              : w("与读取时的 r{0} 比较", [document.current_revision])}
          </Button>
        )}
      </div>
    </div>
  );
  return (
    <section className="plan-form" aria-label={w("引用修订正文")}>
      {actionsContainer ? createPortal(actions, actionsContainer) : actions}
      {review && !document.is_current && (
        <p className="plan-muted">
          {w(
            "此处保留图中引用的历史正文，可查看和回复该修订的批注；新增批注请打开当前计划。"
          )}
        </p>
      )}
      <ReadingLayout
        key={id}
        scope={projectKey ?? session}
        object={id}
        body={document.body}
        reader={reader}
      >
        <MarkdownContent
          body={document.body}
          selectable={!!review}
          annotations={review ? annotations.threads : undefined}
          onAnnotationOpen={review ? annotations.openThread : undefined}
        />
      </ReadingLayout>
      <p className="plan-muted plan-break">{document.citation.uri}</p>
      <ActionDialog
        open={diffOpen}
        onOpenChange={setDiffOpen}
        title={w("修订差异")}
        description={w("比较固定修订 r{0} 与读取时的当前修订 r{1}。", [
          revision,
          document.current_revision,
        ])}
        busy={comparing}
        className="sm:max-w-4xl"
      >
        {comparing && <p role="status">{w("正在读取修订差异…")}</p>}
        {diffError && <Hint error>{diffError}</Hint>}
        {diff && (
          <div className="plan-form">
            <h4>
              r{diff.before.revision} {w("与 r")}
              {diff.after.revision} {w("的变化块")}
            </h4>
            <p>
              {w("标题：")}
              {diff.before.title} → {diff.after.title}
              {w("；状态：")}
              {getStatuses()[diff.before.status]} →{" "}
              {getStatuses()[diff.after.status]}
            </p>
            <p className="plan-muted">
              {w("共同前缀")}
              {diff.common_prefix_lines} {w("行、后缀")}{" "}
              {diff.common_suffix_lines} {w("行。")}
            </p>
            <div className="plan-columns">
              <pre
                className="plan-diff plan-removed"
                aria-label={w("旧版变化块")}
              >
                {diff.removed.join("") || w("（无删除）")}
              </pre>
              <pre
                className="plan-diff plan-added"
                aria-label={w("新版变化块")}
              >
                {diff.added.join("") || w("（无新增）")}
              </pre>
            </div>
          </div>
        )}
      </ActionDialog>
    </section>
  );
}
