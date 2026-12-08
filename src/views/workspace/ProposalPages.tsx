import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint, IconAction } from "./feedback";
import { RefreshCw } from "lucide-react";
import { useTableLayout } from "./TableLayout";
import TablePager from "./TablePager";
import { useCursorJump } from "./useCursorJump";
import { useEffect, useState } from "react";
import { Link, useNavigate, useParams, useSearchParams } from "react-router";
import { Button } from "@/components/ui/button";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { scoped, errorText, type ProposalPage } from "@/lib/plan-api";
import ProposalReview from "./ProposalReview";
import { Choice, FormSelect } from "./controls";

const getLabels = (): Record<string, string> => ({
  pending: w("待审阅"),
  approved: w("已生效"),
  returned: w("已退回"),
});
export default function ProposalPages({
  session,
  base,
  onBusy,
  onDirty,
  guard,
}: {
  session: string;
  base: string;
  onBusy: (value: boolean) => void;
  onDirty: (value: boolean) => void;
  guard: (action: () => void) => void;
}) {
  const w = useWorkspaceI18n();
  const { proposalId } = useParams();
  const navigate = useNavigate();
  const [params, setParams] = useSearchParams();
  const [page, setPage] = useState<ProposalPage | null>(null);
  const [error, setError] = useState("");
  const [epoch, setEpoch] = useState(0);
  const layout = useTableLayout(base, "proposals", [
    { id: "title", label: w("方案"), width: 320 },
    { id: "state", label: w("状态"), width: 100 },
    { id: "revision", label: w("修订"), width: 100 },
  ]);
  const status = params.get("status") ?? "pending";
  const cursor = params.get("cursor");
  const jump = useCursorJump<string>(
    JSON.stringify([session, status, cursor, epoch, proposalId]),
    async (cursor) => {
      const result = await scoped<ProposalPage>(session, "proposal_list", {
        filter: { status: status === "all" ? null : status, cursor, limit: 30 },
      });
      return { next: result.next_cursor, hasItems: result.items.length > 0 };
    },
    (cursor) => {
      const next = new URLSearchParams(params);
      if (cursor) next.set("cursor", cursor);
      else next.delete("cursor");
      setParams(next);
    },
    !page || !!error
  );
  useEffect(() => {
    let live = true;
    if (proposalId) return;
    setPage(null);
    setError("");
    void scoped<ProposalPage>(session, "proposal_list", {
      filter: { status: status === "all" ? null : status, cursor, limit: 30 },
    })
      .then((value) => {
        if (live) setPage(value);
      })
      .catch((e) => {
        if (live) setError(errorText(e));
      });
    return () => {
      live = false;
    };
  }, [session, proposalId, status, cursor, epoch]);
  return (
    <section className="grid gap-3">
      <header className="flex items-center justify-between">
        <h1 className="text-xl font-semibold">{w("方案审阅")}</h1>
        <Button asChild variant="link">
          <Link to={`${base}/reviews`}>{w("操作审批")}</Link>
        </Button>
      </header>
      {proposalId ? (
        <ProposalReview
          key={proposalId}
          session={session}
          projectKey={base.split("/")[2]}
          initialId={proposalId}
          onClose={() => navigate(`${base}/reviews/proposals`)}
          onChanged={() => setEpoch((v) => v + 1)}
          onBusy={onBusy}
          onDirty={onDirty}
          guard={guard}
          routeMode
          onSelect={(id) => navigate(`${base}/reviews/proposals/${id}`)}
        />
      ) : (
        <>
          <div className="plan-table-toolbar">
            <FormSelect
              aria-label={w("审阅状态")}
              value={status}
              onValueChange={(value) => {
                const next = new URLSearchParams(params);
                next.set("status", value);
                next.delete("cursor");
                setParams(next, { replace: true });
              }}
            >
              <Choice value="all">{w("全部")}</Choice>
              {Object.entries(getLabels()).map(([id, label]) => (
                <Choice key={id} value={id}>
                  {label}
                </Choice>
              ))}
            </FormSelect>
            <IconAction
              label={w("刷新方案")}
              onClick={() => setEpoch((v) => v + 1)}
            >
              <RefreshCw />
            </IconAction>
            {error && <Hint error>{error}</Hint>}
            {layout.controls}
            <TablePager
              key={JSON.stringify([session, status, cursor, epoch])}
              jump={jump}
              previousLabel={w("第一页")}
              previousDisabled={!cursor}
              nextDisabled={!page?.next_cursor}
              previous={() => {
                const next = new URLSearchParams(params);
                next.delete("cursor");
                setParams(next);
              }}
              next={() => {
                const next = new URLSearchParams(params);
                if (page?.next_cursor) next.set("cursor", page.next_cursor);
                setParams(next);
              }}
            />
          </div>
          <Table style={layout.style}>
            {layout.colgroup}
            <TableHeader>
              <TableRow>
                <TableHead>{w("方案")}</TableHead>
                <TableHead>{w("状态")}</TableHead>
                <TableHead>{w("修订")}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {page?.items.map((item) => (
                <TableRow key={item.proposal_id}>
                  <TableCell>
                    <Button asChild variant="link" className="h-auto p-0">
                      <Link
                        to={`${base}/reviews/proposals/${item.proposal_id}`}
                      >
                        {item.title}
                      </Link>
                    </Button>
                  </TableCell>
                  <TableCell>{getLabels()[item.status]}</TableCell>
                  <TableCell>r{item.revision}</TableCell>
                </TableRow>
              ))}
              {!page?.items.length && (
                <TableRow>
                  <TableCell
                    colSpan={3}
                    className="text-muted-foreground h-28 text-center"
                  >
                    {w("暂无方案")}
                  </TableCell>
                </TableRow>
              )}
            </TableBody>
          </Table>
        </>
      )}
    </section>
  );
}
