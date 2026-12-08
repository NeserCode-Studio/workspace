import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useState } from "react";
import { Columns3 } from "lucide-react";
import {
  Tooltip,
  TooltipTrigger,
  TooltipContent,
} from "@/components/ui/tooltip";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Slider } from "@/components/ui/slider";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import { readState, stateKey, writeState } from "@/lib/route-state";

interface ColumnSize {
  id: string;
  label: string;
  width: number;
}

export function useTableLayout(
  scope: string,
  view: string,
  columns: ColumnSize[]
) {
  const w = useWorkspaceI18n();
  const key = stateKey(scope, "table-layout", view);
  const [saved, setSaved] = useState(() => ({
    key,
    widths: readState<Record<string, number>>(localStorage, key, {}),
  }));
  const stored =
    saved.key === key
      ? saved.widths
      : readState<Record<string, number>>(localStorage, key, {});
  const widths = columns.map((column) => {
    const width = stored?.[column.id];
    return typeof width === "number" && Number.isFinite(width)
      ? Math.max(80, Math.min(640, width))
      : column.width;
  });
  const update = (next: Record<string, number>) => {
    setSaved({ key, widths: next });
    writeState(localStorage, key, next);
  };
  return {
    style: {
      tableLayout: "fixed" as const,
      width: "100%",
    },
    colgroup: (
      <colgroup>
        {columns.map((column, index) => (
          <col
            key={column.id}
            style={{
              width: `${(widths[index] / widths.reduce((sum, width) => sum + width, 0)) * 100}%`,
            }}
          />
        ))}
      </colgroup>
    ),
    controls: (
      <Popover>
        <Tooltip>
          <TooltipTrigger asChild>
            <PopoverTrigger asChild>
              <Button
                size="icon"
                variant="ghost"
                className="size-8 shrink-0"
                aria-label={w("调整列宽")}
              >
                <Columns3 />
              </Button>
            </PopoverTrigger>
          </TooltipTrigger>
          <TooltipContent>{w("调整列宽")}</TooltipContent>
        </Tooltip>
        <PopoverContent align="end" className="grid w-72 gap-4">
          <p className="text-sm font-medium">{w("调整表格列宽")}</p>
          {columns.map((column, index) => (
            <div key={column.id} className="grid gap-2">
              <Label
                className="flex justify-between"
                htmlFor={`${view}-${column.id}`}
              >
                <span>{column.label}</span>
                <span>
                  {Math.round(
                    (widths[index] /
                      widths.reduce((sum, width) => sum + width, 0)) *
                      100
                  )}
                  %
                </span>
              </Label>
              <Slider
                id={`${view}-${column.id}`}
                aria-label={w("{0}列宽", [column.label])}
                min={80}
                max={640}
                step={8}
                value={[widths[index]]}
                onValueChange={([width]) =>
                  update(
                    Object.fromEntries(
                      columns.map((item, position) => [
                        item.id,
                        position === index ? width : widths[position],
                      ])
                    )
                  )
                }
              />
            </div>
          ))}
          <Button size="sm" variant="ghost" onClick={() => update({})}>
            {w("恢复默认列宽")}
          </Button>
        </PopoverContent>
      </Popover>
    ),
  };
}
