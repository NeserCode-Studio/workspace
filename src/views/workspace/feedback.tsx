import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { type ComponentProps, type ReactNode, useState } from "react";
import { Info, CircleAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";

export function IconAction({
  label,
  children,
  ...props
}: ComponentProps<typeof Button> & { label: string }) {
  const button = (
    <Button
      type="button"
      variant="ghost"
      size="icon"
      {...props}
      aria-label={label}
      className={`size-8 shrink-0 ${props.className ?? ""}`}
    >
      {children}
    </Button>
  );
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        {props.disabled ? (
          <span
            className="inline-flex shrink-0"
            tabIndex={0}
            aria-label={label}
          >
            {button}
          </span>
        ) : (
          button
        )}
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

export function Hint({
  children,
  error = false,
}: {
  children: ReactNode;
  error?: boolean;
}) {
  const w = useWorkspaceI18n();
  const [open, setOpen] = useState(false);
  return (
    <Tooltip open={open} onOpenChange={setOpen}>
      <TooltipTrigger asChild>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          onClick={() => setOpen((value) => !value)}
          className={`size-8 shrink-0 ${error ? "text-destructive" : "text-muted-foreground"}`}
          aria-label={error ? w("查看错误详情") : w("查看说明")}
          role={error ? "alert" : undefined}
        >
          {error ? <CircleAlert /> : <Info />}
        </Button>
      </TooltipTrigger>
      <TooltipContent className="max-w-sm break-words whitespace-pre-wrap">
        {children}
      </TooltipContent>
    </Tooltip>
  );
}
