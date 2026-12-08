import { translateWorkspace as w } from "@/lib/workspace-i18n";
export async function findCursorPage<C extends string | number>(
  target: number,
  load: (cursor: C | null) => Promise<{ next: C | null; hasItems: boolean }>,
  active: () => boolean = () => true
): Promise<{ cursor: C | null; page: number } | null> {
  if (!Number.isSafeInteger(target) || target < 1)
    throw new Error(w("页码必须是正整数"));
  let cursor: C | null = null;
  let previous: C | null = null;
  const seen = new Set<C>();
  for (let page = 1; page <= target; page++) {
    if (!active()) return null;
    const result = await load(cursor);
    if (!active()) return null;
    if (!result.hasItems && result.next === null && page > 1)
      return { cursor: previous, page: page - 1 };
    if (page === target || result.next === null) return { cursor, page };
    if (seen.has(result.next))
      throw new Error(w("分页游标重复，请刷新列表后重试"));
    seen.add(result.next);
    previous = cursor;
    cursor = result.next;
  }
  return null;
}
