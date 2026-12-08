import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useState } from "react";
import { ChevronLeft, ChevronRight, CornerDownLeft } from "lucide-react";
import { Input } from "@/components/ui/input";
import { toast } from "sonner";
import { errorText } from "@/lib/plan-api";
import {
  Pagination,
  PaginationContent,
  PaginationItem,
} from "@/components/ui/pagination";
import { IconAction } from "./feedback";

export default function TablePager({
  previous,
  next,
  previousDisabled,
  nextDisabled,
  label,
  previousLabel: suppliedPreviousLabel,
  jump,
}: {
  previous: () => void;
  next: () => void;
  previousDisabled: boolean;
  nextDisabled: boolean;
  label?: string;
  previousLabel?: string;
  jump?: {
    current?: number;
    total?: number;
    disabled?: boolean;
    onJump: (page: number) => void | Promise<void>;
  };
}) {
  const w = useWorkspaceI18n();
  const previousLabel = suppliedPreviousLabel ?? w("上一页");
  const [target, setTarget] = useState("");
  const [jumping, setJumping] = useState(false);
  const total = jump?.total === undefined ? undefined : Math.max(1, jump.total);
  const valid =
    /^[1-9]\d*$/.test(target) && Number.isSafeInteger(Number(target));
  async function go() {
    if (!jump || !valid || jumping || jump.disabled) return;
    setJumping(true);
    try {
      await jump.onJump(
        Math.min(Number(target), total ?? Number.MAX_SAFE_INTEGER)
      );
      setTarget("");
    } catch (error) {
      toast.error(errorText(error));
    } finally {
      setJumping(false);
    }
  }
  return (
    <Pagination className="mx-0 w-auto shrink-0" aria-label={w("表格分页")}>
      <PaginationContent>
        <PaginationItem>
          <IconAction
            label={previousLabel}
            disabled={previousDisabled || jumping}
            onClick={previous}
          >
            <ChevronLeft />
          </IconAction>
        </PaginationItem>
        {(label || jump?.current) && (
          <PaginationItem className="text-muted-foreground text-xs tabular-nums">
            {label ?? `${jump?.current}${total ? `/${total}` : ""}`}
          </PaginationItem>
        )}
        <PaginationItem>
          <IconAction
            label={w("下一页")}
            disabled={nextDisabled || jumping}
            onClick={next}
          >
            <ChevronRight />
          </IconAction>
        </PaginationItem>
        {jump && (
          <PaginationItem className="ml-1 flex items-center gap-1">
            <Input
              aria-label={w("跳转页码")}
              placeholder={w("页码")}
              title={
                total ? w("输入页码，最多 {0} 页", [total]) : w("输入目标页码")
              }
              inputMode="numeric"
              className="h-8 w-14 px-2 text-center text-xs tabular-nums"
              value={target}
              disabled={jump.disabled || jumping}
              onChange={(event) => setTarget(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  event.stopPropagation();
                  void go();
                }
              }}
            />
            <IconAction
              label={jumping ? w("正在跳转") : w("跳转到指定页")}
              disabled={!valid || jump.disabled || jumping}
              onClick={() => void go()}
            >
              <CornerDownLeft />
            </IconAction>
          </PaginationItem>
        )}
      </PaginationContent>
    </Pagination>
  );
}
