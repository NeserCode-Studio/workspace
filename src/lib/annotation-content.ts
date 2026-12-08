import type { AnnotationThread } from "./plan-api";

export function annotationSegments(
  length: number,
  ranges: { start: number; end: number }[],
  markers: { offset: number; id: string }[]
) {
  const points = [
    ...new Set([
      0,
      length,
      ...ranges.flatMap((range) => [range.start, range.end]),
      ...markers.map((marker) => marker.offset),
    ]),
  ].sort((a, b) => a - b);
  return points.map((start, index) => ({
    start,
    end: points[index + 1] ?? start,
    highlighted: ranges.some(
      (range) => range.start <= start && range.end > start
    ),
    markers: markers
      .filter((marker) => marker.offset === start)
      .map((marker) => marker.id),
  }));
}

export function annotationsForSource(
  threads: AnnotationThread[],
  documentId: string,
  revision: number,
  proposalId?: string
) {
  return threads.filter(
    (thread) =>
      thread.document_id === documentId &&
      thread.document_revision === revision &&
      (thread.proposal_id ?? undefined) === proposalId &&
      !!thread.selection
  );
}
