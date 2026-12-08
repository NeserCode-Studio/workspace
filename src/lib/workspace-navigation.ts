export function workspaceIdentity(location: {
  pathname: string;
  search: string;
}) {
  const search = new URLSearchParams(location.search);
  return JSON.stringify([
    location.pathname,
    search.get("view") ?? "overview",
    ...[
      "doc",
      "new",
      "kind",
      "task",
      "status",
      "graph",
      "root",
      "depth",
      "inactive",
      "node",
      "evidence",
      "er",
    ].map((key) => search.get(key)),
  ]);
}
