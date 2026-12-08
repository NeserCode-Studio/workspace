import { useViewQuery } from "./useViewQuery";

export function usePageQuery(key = "page") {
  const [params, update] = useViewQuery();
  const candidate = Number(params.get(key));
  const page =
    Number.isSafeInteger(candidate) && candidate >= 0 ? candidate : 0;
  const setPage = (value: number) =>
    update({ [key]: value > 0 ? String(value) : null });
  return [page, setPage] as const;
}
