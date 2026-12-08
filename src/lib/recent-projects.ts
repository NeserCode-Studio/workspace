export interface ProjectLocation {
  vault: string;
  project_id: string;
  name: string;
}
export interface RecentProject extends ProjectLocation {
  opened_at: number;
}
const key = "plan-recent-projects-v1";
export function projectKey(vault: string, projectId: string): string {
  return JSON.stringify([
    vault.trim().replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase(),
    projectId.trim(),
  ]);
}
export function readRecentProjects(): RecentProject[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(key) ?? "[]");
    if (!Array.isArray(value)) return [];
    const seen = new Set<string>();
    return value
      .filter(
        (item): item is RecentProject =>
          !!item &&
          typeof item.vault === "string" &&
          typeof item.project_id === "string" &&
          typeof item.name === "string" &&
          typeof item.opened_at === "number" &&
          Number.isFinite(item.opened_at) &&
          !!item.vault.trim() &&
          !!item.project_id.trim()
      )
      .sort((a, b) => b.opened_at - a.opened_at)
      .filter((item) => {
        const id = projectKey(item.vault, item.project_id);
        if (seen.has(id)) return false;
        seen.add(id);
        return true;
      })
      .slice(0, 12);
  } catch {
    return [];
  }
}
export function rememberProject(project: RecentProject): RecentProject[] {
  const next = [
    project,
    ...readRecentProjects().filter(
      (item) =>
        projectKey(item.vault, item.project_id) !==
        projectKey(project.vault, project.project_id)
    ),
  ].slice(0, 12);
  try {
    localStorage.setItem(key, JSON.stringify(next));
  } catch {
    /* History is optional. */
  }
  return next;
}
export function clearRecentProjects(): void {
  try {
    localStorage.removeItem(key);
  } catch {
    /* History is optional. */
  }
}
