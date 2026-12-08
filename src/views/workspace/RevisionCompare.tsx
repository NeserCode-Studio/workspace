import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { useEffect, useState } from "react";
import { Link, useParams, useSearchParams } from "react-router";
import { Button } from "@/components/ui/button";
import { errorText, scoped, type Diff } from "@/lib/plan-api";
import ProposalDiff from "./ProposalDiff";

export default function RevisionCompare({ session }: { session: string }) {
  const w = useWorkspaceI18n();
  const { projectKey, documentId } = useParams();
  const [params] = useSearchParams();
  const from = Number(params.get("from"));
  const to = Number(params.get("to"));
  const [diff, setDiff] = useState<Diff | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    setDiff(null);
    setError("");
    if (
      !Number.isSafeInteger(from) ||
      !Number.isSafeInteger(to) ||
      from < 1 ||
      to < 1
    ) {
      setError(w("请指定两个有效的固定修订。"));
      return;
    }
    void scoped<Diff>(session, "diff", {
      document_id: documentId,
      before: from,
      after: to,
    })
      .then((value) => {
        if (live) setDiff(value);
      })
      .catch((cause) => {
        if (live) setError(errorText(cause));
      });
    return () => {
      live = false;
    };
  }, [session, documentId, from, to, w]);
  const base = `/projects/${projectKey}/documents/${documentId}`;
  return (
    <section className="grid gap-3">
      <header className="flex items-center justify-between gap-2">
        <h1 className="text-xl font-semibold">
          {w("修订比较 · r")}
          {from} → r{to}
        </h1>
        <Button asChild variant="link">
          <Link to={base}>{w("返回正文")}</Link>
        </Button>
      </header>
      {error ? (
        <Hint error>{error}</Hint>
      ) : !diff ? (
        <p role="status">{w("正在读取固定修订…")}</p>
      ) : (
        <>
          <p className="text-sm">
            {diff.before.title} → {diff.after.title}
          </p>
          <div className="flex gap-2">
            <Button asChild variant="outline" size="sm">
              <Link to={`${base}/revisions/${from}`}>
                {w("阅读 r")}
                {from}
              </Link>
            </Button>
            <Button asChild variant="outline" size="sm">
              <Link to={`${base}/revisions/${to}`}>
                {w("阅读 r")}
                {to}
              </Link>
            </Button>
          </div>
          <ProposalDiff
            before={diff.before.body}
            after={diff.after.body}
            disabled={false}
          />
        </>
      )}
    </section>
  );
}
