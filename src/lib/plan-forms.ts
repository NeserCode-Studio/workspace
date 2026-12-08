import type { ModelConfig, Reference } from "./plan-api";
import { translateWorkspace as w } from "./workspace-i18n";

export const taskTransitions: Record<string, string[]> = {
  todo: ["todo", "in_progress", "cancelled"],
  in_progress: [
    "in_progress",
    "todo",
    "blocked",
    "ready_for_review",
    "cancelled",
  ],
  blocked: ["blocked", "todo", "in_progress", "cancelled"],
  ready_for_review: [
    "ready_for_review",
    "in_progress",
    "blocked",
    "done",
    "cancelled",
    "todo",
  ],
  done: ["done", "todo"],
  cancelled: ["cancelled", "todo"],
};
export function lines(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
}
export function parseReferences(text: string): Reference[] {
  return lines(text).map((line) => {
    const match = /^([^\s@]+)@(\d+)$/.exec(line);
    const revision = Number(match?.[2]);
    if (!match || !Number.isSafeInteger(revision) || revision < 1)
      throw new Error(w("引用格式应为 ID@修订号，每行一项：{0}", [line]));
    return { document_id: match[1], revision };
  });
}
export function desiredModel(index: {
  desired_generation: string | null;
  generations: { id: string; config: ModelConfig }[];
}): ModelConfig | null {
  return (
    index.generations.find((item) => item.id === index.desired_generation)
      ?.config ?? null
  );
}
