import {
  Graph,
  layout,
  type GraphLabel,
  type NodeLabel,
  type EdgeLabel,
} from "@dagrejs/dagre";
import type { GraphSnapshot } from "./plan-api";

export const NODE_WIDTH = 244;
export const NODE_HEIGHT = 118;

export function layoutGraph(snapshot: GraphSnapshot, direction: "LR" | "TB") {
  const graph = new Graph<GraphLabel, NodeLabel, EdgeLabel>({
    multigraph: true,
  });
  graph.setGraph({
    rankdir: direction,
    nodesep: 32,
    ranksep: 100,
    edgesep: 18,
    marginx: 28,
    marginy: 28,
  });
  graph.setDefaultEdgeLabel(() => ({}));
  for (const node of snapshot.nodes)
    graph.setNode(node.document_id, { width: NODE_WIDTH, height: NODE_HEIGHT });
  for (const edge of snapshot.edges) {
    if (graph.hasNode(edge.source_id) && graph.hasNode(edge.target_id)) {
      graph.setEdge(
        edge.source_id,
        edge.target_id,
        { width: 44, height: 20, labelpos: "c" },
        edge.relation_id
      );
    }
  }
  layout(graph);
  return {
    width: Math.max(300, graph.graph().width ?? 0),
    height: Math.max(180, graph.graph().height ?? 0),
    nodes: snapshot.nodes.map((node) => {
      const position = graph.node(node.document_id);
      return {
        ...node,
        x: (position.x ?? 0) - NODE_WIDTH / 2,
        y: (position.y ?? 0) - NODE_HEIGHT / 2,
      };
    }),
    edges: snapshot.edges
      .filter((edge) =>
        graph.hasEdge(edge.source_id, edge.target_id, edge.relation_id)
      )
      .map((edge) => {
        const value = graph.edge(
          edge.source_id,
          edge.target_id,
          edge.relation_id
        );
        return {
          ...edge,
          points: value.points ?? [],
          x: value.x ?? 0,
          y: value.y ?? 0,
        };
      }),
  };
}
