import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import {
  Children,
  isValidElement,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
  type ReactElement,
} from "react";
import { Check, ChevronsUpDown } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input as InputPrimitive } from "@/components/ui/input";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { cn } from "@/lib/utils";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog";
import {
  HoverCard,
  HoverCardContent,
  HoverCardTrigger,
} from "@/components/ui/hover-card";

import { DisabledContext } from "./form-context";
import BackToTop from "./BackToTop";

export function FormInput({
  className,
  ...props
}: ComponentProps<typeof InputPrimitive>) {
  return <InputPrimitive className={cn("h-8 text-sm", className)} {...props} />;
}

export function ActionDialog({
  title,
  description,
  trigger,
  children,
  footer,
  toolbar,
  busy = false,
  open,
  onOpenChange,
  className,
  onCloseAutoFocus,
}: {
  title: ReactNode;
  description: string;
  trigger?: ReactElement;
  children: ReactNode;
  footer?: ReactNode;
  toolbar?: ReactNode;
  busy?: boolean;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  className?: string;
  onCloseAutoFocus?: (event: Event) => void;
}) {
  const inherited = useContext(DisabledContext);
  const [localOpen, setLocalOpen] = useState(false);
  const locked = busy || inherited;
  const returnFocus = useRef<HTMLElement | null>(null);
  const scrollContainer = useRef<HTMLDivElement>(null);
  return (
    <Dialog
      open={open ?? localOpen}
      onOpenChange={(next) => {
        if (locked) return;
        setLocalOpen(next);
        onOpenChange?.(next);
      }}
    >
      {trigger && (
        <DialogTrigger asChild disabled={locked}>
          {trigger}
        </DialogTrigger>
      )}
      <DialogContent
        aria-busy={locked}
        className={cn(
          "plan-dialog flex max-h-[calc(100dvh-1rem)] w-[calc(100%-1rem)] flex-col gap-0 overflow-hidden p-0 sm:max-h-[calc(100dvh-3rem)] sm:w-[calc(100%-2rem)]",
          className
        )}
        showCloseButton={!locked}
        onOpenAutoFocus={() => {
          if (document.activeElement instanceof HTMLElement) {
            returnFocus.current = document.activeElement;
          }
        }}
        onCloseAutoFocus={(event) => {
          if (
            document.querySelector(
              '[role="dialog"][data-state="open"], [role="alertdialog"][data-state="open"]'
            )
          ) {
            event.preventDefault();
            return;
          }
          if (onCloseAutoFocus) {
            onCloseAutoFocus(event);
            return;
          }
          if (returnFocus.current?.isConnected) {
            event.preventDefault();
            returnFocus.current.focus({ preventScroll: true });
          }
        }}
        onEscapeKeyDown={(event) => {
          if (locked) event.preventDefault();
        }}
        onInteractOutside={(event) => {
          if (locked) event.preventDefault();
        }}
        onSubmit={(event) => event.stopPropagation()}
      >
        <DialogHeader className="shrink-0 gap-1 px-3 pt-3 pr-10 pb-2 text-left sm:px-4 sm:pr-12">
          <DialogTitle className="flex items-center gap-2 text-left leading-snug break-words">
            {title}
          </DialogTitle>
          <DialogDescription>{description}</DialogDescription>
        </DialogHeader>
        {toolbar && (
          <div className="plan-dialog-toolbar shrink-0 border-b px-3 pb-2 sm:px-4">
            {toolbar}
          </div>
        )}
        <div
          ref={scrollContainer}
          className="relative isolate flex min-h-0 flex-1 flex-col overflow-hidden"
        >
          <ScrollArea
            className="plan-dialog-scroll flex min-h-0 flex-1 flex-col [&>[data-slot=scroll-area-viewport]]:h-auto [&>[data-slot=scroll-area-viewport]]:min-h-0 [&>[data-slot=scroll-area-viewport]]:flex-1 [&>[data-slot=scroll-area-viewport]]:overscroll-contain"
            type="auto"
          >
            <div className="plan-dialog-body plan-form px-3 pt-1 pb-3 sm:px-4">
              {children}
            </div>
          </ScrollArea>
          <BackToTop
            key={String(open ?? localOpen)}
            container={scrollContainer}
          />
        </div>
        {footer && (
          <div className="plan-dialog-footer flex shrink-0 flex-col items-start gap-2 border-t px-3 py-2 sm:px-4">
            {footer}
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}

export function DetailDialog({
  title,
  icon,
  children,
  ...props
}: Omit<ComponentProps<typeof ActionDialog>, "trigger"> & {
  icon?: ReactNode;
}) {
  return (
    <ActionDialog
      {...props}
      title={title}
      className={cn("sm:max-w-3xl", props.className)}
      trigger={
        <Button
          variant="ghost"
          type="button"
          size="sm"
          className="h-8 w-fit max-w-full justify-self-start text-left"
        >
          {icon}
          {title}
        </Button>
      }
    >
      <div className="plan-form">{children}</div>
    </ActionDialog>
  );
}

export function InfoHoverCard({
  trigger,
  children,
}: {
  trigger: ReactElement;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  return (
    <HoverCard open={open} onOpenChange={setOpen} openDelay={200}>
      <HoverCardTrigger asChild onClick={() => setOpen(true)}>
        {trigger}
      </HoverCardTrigger>
      <HoverCardContent
        align="start"
        className="w-80 max-w-[calc(100vw-2rem)] space-y-2 text-sm break-words"
      >
        {children}
      </HoverCardContent>
    </HoverCard>
  );
}
export function DetailHoverCard({
  title,
  description,
  children,
  busy = false,
}: {
  title: ReactNode;
  description: string;
  children: ReactNode;
  busy?: boolean;
}) {
  const inherited = useContext(DisabledContext);
  const [open, setOpen] = useState(false);
  const id = useId();
  const disabled = busy || inherited;
  return (
    <HoverCard open={open && !disabled} onOpenChange={setOpen} openDelay={200}>
      <HoverCardTrigger
        asChild
        onFocus={() => setOpen(true)}
        onClick={() => setOpen(true)}
        onKeyDown={(event) => {
          if (event.key === "Escape") {
            setOpen(false);
            event.stopPropagation();
          }
        }}
      >
        <Button
          size="sm"
          variant="outline"
          type="button"
          disabled={disabled}
          aria-expanded={open && !disabled}
          aria-controls={open && !disabled ? id : undefined}
        >
          {title}
        </Button>
      </HoverCardTrigger>
      <HoverCardContent
        id={id}
        align="start"
        onEscapeKeyDown={(event) => {
          event.stopPropagation();
          setOpen(false);
        }}
        className="w-80 max-w-[calc(100vw-2rem)] p-0 text-sm break-words"
      >
        <ScrollArea className="flex max-h-72 min-h-0 flex-col [&>[data-slot=scroll-area-viewport]]:h-auto [&>[data-slot=scroll-area-viewport]]:min-h-0 [&>[data-slot=scroll-area-viewport]]:flex-1 [&>[data-slot=scroll-area-viewport]]:overscroll-contain">
          <div className="space-y-2 p-3">
            <p className="font-medium">{title}</p>
            <p className="text-muted-foreground text-xs">{description}</p>
            {children}
          </div>
        </ScrollArea>
      </HoverCardContent>
    </HoverCard>
  );
}
export function FormFieldset({
  disabled,
  ...props
}: ComponentProps<"fieldset">) {
  const inherited = useContext(DisabledContext);
  return (
    <DisabledContext.Provider value={!!disabled || inherited}>
      <fieldset disabled={disabled || inherited} {...props} />
    </DisabledContext.Provider>
  );
}
export function FormCheckbox({
  disabled,
  ...props
}: ComponentProps<typeof Checkbox>) {
  const inherited = useContext(DisabledContext);
  return <Checkbox disabled={disabled || inherited} {...props} />;
}

export function Choice({
  children,
}: {
  value: string | number;
  disabled?: boolean;
  children: ReactNode;
}) {
  return <>{children}</>;
}
function optionText(value: ReactNode): string {
  return Children.toArray(value)
    .map((child) =>
      isValidElement<{ children?: ReactNode }>(child)
        ? optionText(child.props.children)
        : String(child)
    )
    .join("");
}
export function FormSelect({
  id,
  value,
  onValueChange,
  disabled,
  children,
  className,
  ...props
}: {
  id?: string;
  value: string | number;
  onValueChange: (value: string) => void;
  disabled?: boolean;
  children: ReactNode;
  className?: string;
  "aria-label"?: string;
}) {
  const w = useWorkspaceI18n();
  const inherited = useContext(DisabledContext);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (disabled || inherited) setOpen(false);
  }, [disabled, inherited]);
  const empty = useId();
  const options = Children.toArray(children).filter(
    isValidElement<{
      value: string | number;
      disabled?: boolean;
      children: ReactNode;
    }>
  );
  if (options.length > 6) {
    return (
      <SearchCombobox
        value={String(value)}
        onValueChange={onValueChange}
        disabled={disabled || inherited}
        label={props["aria-label"] ?? w("选择选项")}
        placeholder={w("选择选项")}
        className={cn("plan-select", className)}
        groups={[
          {
            label: props["aria-label"] ?? w("可选项"),
            items: options.map((option) => ({
              value: String(option.props.value),
              label: optionText(option.props.children),
              disabled: option.props.disabled,
            })),
          },
        ]}
      />
    );
  }
  return (
    <Select
      open={open && !disabled && !inherited}
      onOpenChange={(next) => setOpen(next && !disabled && !inherited)}
      value={String(value) || empty}
      onValueChange={(next) => {
        if (!disabled && !inherited) onValueChange(next === empty ? "" : next);
      }}
      disabled={disabled || inherited}
    >
      <SelectTrigger
        id={id}
        {...props}
        size="sm"
        className={cn("plan-select", className)}
      >
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {options.map((option) => (
          <SelectItem
            key={String(option.props.value)}
            value={String(option.props.value) || empty}
            disabled={option.props.disabled}
          >
            {option.props.children}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
export function SearchCombobox({
  value,
  onValueChange,
  groups,
  placeholder,
  searchPlaceholder: suppliedSearchPlaceholder,
  emptyText: empty,
  disabled,
  label,
  footer,
  allowCustomValue = false,
  className,
  compactIcon,
}: {
  value: string;
  onValueChange: (value: string) => void;
  groups: {
    label: string;
    items: {
      value: string;
      label: string;
      detail?: string;
      keywords?: string[];
      disabled?: boolean;
    }[];
  }[];
  placeholder: string;
  searchPlaceholder?: string;
  emptyText?: string;
  disabled?: boolean;
  label: string;
  footer?: ReactNode;
  allowCustomValue?: boolean;
  className?: string;
  compactIcon?: ReactNode;
}) {
  const w = useWorkspaceI18n();
  const inherited = useContext(DisabledContext);
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const searchPlaceholder = suppliedSearchPlaceholder ?? w("搜索…");
  const emptyText = empty ?? w("没有匹配项");
  useEffect(() => {
    if (disabled || inherited) setOpen(false);
  }, [disabled, inherited]);
  const id = useId();
  const selected = groups
    .flatMap((group) => group.items)
    .find((item) => item.value === value);
  const custom = search.trim();
  function choose(next: string) {
    if (disabled || inherited) return;
    if (
      groups.some((group) =>
        group.items.some((item) => item.value === next && item.disabled)
      )
    )
      return;
    onValueChange(next);
    setOpen(false);
  }
  return (
    <Popover
      modal
      open={open && !disabled && !inherited}
      onOpenChange={(next) => {
        setOpen(next && !disabled && !inherited);
        if (next) setSearch("");
      }}
    >
      <PopoverTrigger asChild>
        <Button
          variant="outline"
          type="button"
          role="combobox"
          aria-label={label}
          aria-expanded={open && !disabled && !inherited}
          aria-controls={open && !disabled && !inherited ? id : undefined}
          disabled={disabled || inherited}
          className={cn(
            "h-8 justify-between text-left font-normal",
            !compactIcon && "plan-combobox",
            className,
            compactIcon && "size-8 justify-center p-0"
          )}
          title={selected?.label}
        >
          {compactIcon ?? (
            <>
              <span className="min-w-0 truncate">
                {selected?.label ??
                  (allowCustomValue && value ? value : placeholder)}
              </span>
              <ChevronsUpDown
                className="text-muted-foreground size-4 shrink-0"
                aria-hidden="true"
              />
            </>
          )}
        </Button>
      </PopoverTrigger>
      <PopoverContent
        id={id}
        aria-label={label}
        align="start"
        className="w-[var(--radix-popover-trigger-width)] max-w-[calc(100vw-2rem)] min-w-64 p-0"
      >
        <Command>
          <CommandInput
            value={search}
            onValueChange={setSearch}
            placeholder={searchPlaceholder}
            aria-label={searchPlaceholder}
          />
          <ScrollArea
            className="plan-combobox-scroll flex max-h-60 min-h-0 flex-col [&>[data-slot=scroll-area-viewport]]:h-auto [&>[data-slot=scroll-area-viewport]]:min-h-0 [&>[data-slot=scroll-area-viewport]]:flex-1 [&>[data-slot=scroll-area-viewport]]:overscroll-contain"
            type="auto"
          >
            <CommandList className="max-h-none overflow-visible">
              <CommandEmpty>{emptyText}</CommandEmpty>
              {groups.map(
                (group) =>
                  group.items.length > 0 && (
                    <CommandGroup key={group.label} heading={group.label}>
                      {group.items.map((item) => (
                        <CommandItem
                          key={item.value}
                          value={item.value}
                          disabled={item.disabled}
                          title={item.label}
                          keywords={[
                            item.label,
                            item.detail ?? "",
                            ...(item.keywords ?? []),
                          ]}
                          onSelect={() => choose(item.value)}
                        >
                          <Check
                            className={cn(
                              "size-4 shrink-0",
                              value === item.value ? "opacity-100" : "opacity-0"
                            )}
                            aria-hidden="true"
                          />
                          <span className="min-w-0">
                            <span className="block truncate">{item.label}</span>
                            {item.detail && (
                              <span className="text-muted-foreground block truncate text-xs">
                                {item.detail}
                              </span>
                            )}
                          </span>
                        </CommandItem>
                      ))}
                    </CommandGroup>
                  )
              )}
              {allowCustomValue &&
                custom &&
                !groups.some((group) =>
                  group.items.some((item) => item.value === custom)
                ) && (
                  <CommandGroup heading={w("手动指定")}>
                    <CommandItem
                      value={`custom:${custom}`}
                      keywords={[custom]}
                      onSelect={() => choose(custom)}
                    >
                      {w("使用 ID：")}
                      {custom}
                    </CommandItem>
                  </CommandGroup>
                )}
            </CommandList>
          </ScrollArea>
        </Command>
        {footer && <div className="border-t p-2">{footer}</div>}
      </PopoverContent>
    </Popover>
  );
}
