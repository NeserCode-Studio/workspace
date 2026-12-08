import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { Button } from "@/components/ui/button";
import { useEffect, useState } from "react";
import {
  errorText,
  scoped,
  getStatuses,
  type Summary,
  type Relation,
  type Revision,
  type Document,
} from "@/lib/plan-api";
import { formatWorkspaceDate } from "@/lib/workspace-i18n";
import RevisionDialog from "./RevisionDialog";
import { SearchCombobox } from "./controls";

export default function DocumentPicker({
  session,
  kind,
  disabled,
  relatedTo,
  onChoose,
}: {
  session: string;
  kind: "task" | "evidence";
  disabled: boolean;
  relatedTo?: string;
  onChoose: (document: Summary) => void;
}) {
  const w = useWorkspaceI18n();
  const [offset, setOffset] = useState(0);
  const [rows, setRows] = useState<Summary[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [refresh, setRefresh] = useState(0);
  const [more, setMore] = useState(false);
  const [related, setRelated] = useState<string[]>([]);
  const [relatedRows, setRelatedRows] = useState<Summary[]>([]);
  const [dates, setDates] = useState<Record<string, number>>({});
  const [selected, setSelected] = useState("");
  const [preview, setPreview] = useState<Summary | null>(null);
  useEffect(() => {
    let live = true;
    setRelated([]);
    setRelatedRows([]);
    if (relatedTo)
      void scoped<Relation[]>(session, "relations")
        .then(async (value) => {
          if (!live) return;
          const ids = [
            ...new Set(
              value
                .filter(
                  (row) =>
                    row.active &&
                    (row.source_id === relatedTo || row.target_id === relatedTo)
                )
                .map((row) =>
                  row.source_id === relatedTo ? row.target_id : row.source_id
                )
            ),
          ];
          setRelated(ids);
          const documents = await Promise.allSettled(
            ids.map((id) =>
              scoped<Document>(session, "get", {
                document_id: id,
                revision: null,
              })
            )
          );
          if (live)
            setRelatedRows(
              documents.flatMap((result) =>
                result.status === "fulfilled" ? [result.value] : []
              )
            );
        })
        .catch((error) => {
          if (live) setError(errorText(error));
        });
    return () => {
      live = false;
    };
  }, [session, relatedTo, refresh]);
  useEffect(() => {
    let live = true;
    setLoading(true);
    setError("");
    void scoped<Summary[]>(session, "list", { offset, limit: 100 })
      .then(async (value) => {
        if (!live) return;
        setRows((previous) =>
          offset === 0
            ? value
            : [
                ...previous.filter(
                  (row) =>
                    !value.some((next) => next.document_id === row.document_id)
                ),
                ...value,
              ]
        );
        setMore(value.length === 100);
        if (kind === "evidence")
          await Promise.allSettled(
            value
              .filter((row) => row.kind === kind)
              .map(async (row) => {
                const history = await scoped<Revision[]>(session, "history", {
                  document_id: row.document_id,
                  offset: 0,
                });
                const current = history.find(
                  (revision) => revision.revision === row.revision
                );
                if (live && current)
                  setDates((previous) => ({
                    ...previous,
                    [row.document_id]: current.created_at,
                  }));
              })
          );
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
  }, [session, offset, refresh, kind]);
  const available = [
    ...relatedRows,
    ...rows.filter(
      (row) =>
        !relatedRows.some((related) => related.document_id === row.document_id)
    ),
  ]
    .filter(
      (row) =>
        row.kind === kind &&
        !["archived", "superseded", "rejected"].includes(row.status)
    )
    .sort(
      (a, b) =>
        Number(related.includes(b.document_id)) -
          Number(related.includes(a.document_id)) ||
        (dates[b.document_id] ?? 0) - (dates[a.document_id] ?? 0) ||
        a.document_id.localeCompare(b.document_id)
    );
  const chosen = available.find((row) => row.document_id === selected);
  return (
    <div className="plan-form">
      <p className="plan-muted">
        {w("已加载 {0} 份可选文档", [available.length])}
      </p>
      {loading && <p role="status">{w("读取可选文档…")}</p>}
      {error && <Hint error>{error}</Hint>}
      <SearchCombobox
        label={kind === "task" ? w("选择任务文档") : w("选择证据文档")}
        value={selected}
        placeholder={kind === "task" ? w("选择任务文档") : w("选择证据文档")}
        disabled={disabled || loading}
        searchPlaceholder={w("搜索已加载的标题或 ID…")}
        groups={[
          {
            label: w("与本任务直接关联"),
            rows: available.filter((row) => related.includes(row.document_id)),
          },
          {
            label:
              kind === "evidence"
                ? w("其他证据 · 最近修订优先")
                : w("可选任务"),
            rows: available.filter((row) => !related.includes(row.document_id)),
          },
        ].map((group) => ({
          label: group.label,
          items: group.rows.map((row) => ({
            value: row.document_id,
            label: row.title,
            detail: `${row.document_id} · ${getStatuses()[row.status]} · r${row.revision}${dates[row.document_id] ? ` · ${formatWorkspaceDate(dates[row.document_id])}` : ""}`,
          })),
        }))}
        onValueChange={setSelected}
      />
      {chosen && (
        <div className="plan-row">
          <Button
            type="button"
            variant="outline"
            disabled={disabled}
            onClick={() => setPreview(chosen)}
          >
            {w("预览固定正文")}
          </Button>
          <Button
            type="button"
            disabled={disabled || loading}
            onClick={() => onChoose(chosen)}
          >
            {w("关联此修订")}
          </Button>
        </div>
      )}
      {!loading && !error && available.length === 0 && (
        <p className="plan-muted">
          {w("尚无可选文档；可继续加载目录或由 Agent 补充证据。")}
        </p>
      )}
      <div className="plan-row">
        <Button
          variant="outline"
          type="button"
          disabled={disabled || loading || !more}
          onClick={() => setOffset((n) => n + 100)}
        >
          {w("加载更多")}
        </Button>
        <Button
          variant="outline"
          type="button"
          disabled={disabled || loading}
          onClick={() => {
            setOffset(0);
            setRows([]);
            setDates({});
            setSelected("");
            setRefresh((n) => n + 1);
          }}
        >
          {w("刷新目录")}
        </Button>
      </div>
      <RevisionDialog
        session={session}
        reference={
          preview
            ? { document_id: preview.document_id, revision: preview.revision }
            : null
        }
        onClose={() => setPreview(null)}
        busy={disabled}
        onEdit={() => setPreview(null)}
      />
    </div>
  );
}
