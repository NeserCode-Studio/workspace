import type { ReactNode } from "react";

export default function RoutePanel({
  title,
  description,
  children,
  footer,
  toolbar,
}: {
  title: ReactNode;
  description: string;
  children: ReactNode;
  footer?: ReactNode;
  toolbar?: ReactNode;
  [key: string]: unknown;
}) {
  return (
    <section className="flex min-h-0 flex-col gap-3">
      <header className="plan-page-header">
        <h2 className="font-semibold">{title}</h2>
        <p className="text-muted-foreground text-sm">{description}</p>
      </header>
      {toolbar}
      <div className="grid min-w-0 gap-3">{children}</div>
      {footer && (
        <div className="plan-route-footer flex flex-wrap gap-2 border-t py-3">
          {footer}
        </div>
      )}
    </section>
  );
}
