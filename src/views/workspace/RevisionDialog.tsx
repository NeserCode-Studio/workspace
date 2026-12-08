import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useState } from "react";
import type { Reference } from "@/lib/plan-api";
import { ActionDialog } from "./controls";
import RevisionReader from "./RevisionReader";

export default function RevisionDialog({
  session,
  reference,
  onClose,
  onEdit,
  busy = false,
}: {
  session: string;
  reference: Reference | null;
  onClose: () => void;
  onEdit: (id: string) => void;
  busy?: boolean;
}) {
  const w = useWorkspaceI18n();
  const [actionsContainer, setActionsContainer] =
    useState<HTMLDivElement | null>(null);
  return (
    <ActionDialog
      open={!!reference}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title={
        reference
          ? w("引用正文 · {0} / r{1}", [
              reference.document_id,
              reference.revision,
            ])
          : w("引用正文")
      }
      description={w("按所选的固定修订读取正文，保留来源与版本信息。")}
      busy={busy}
      className="sm:max-w-4xl"
      toolbar={<div ref={setActionsContainer} />}
    >
      {reference && (
        <RevisionReader
          key={`${session}:${reference.document_id}:${reference.revision}`}
          session={session}
          id={reference.document_id}
          revision={reference.revision}
          actionsContainer={actionsContainer}
          onEdit={onEdit}
        />
      )}
    </ActionDialog>
  );
}
