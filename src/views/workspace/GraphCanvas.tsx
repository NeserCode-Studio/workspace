import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { useEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "@/composables";
import {
  ReactFlow,
  useNodesState,
  Background,
  Handle,
  Position,
  MarkerType,
  type Node,
  type NodeProps,
  type ReactFlowInstance,
  type Viewport,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import { Button } from "@/components/ui/button";
import { Maximize, ZoomIn, ZoomOut } from "lucide-react";
import {
  errorText,
  getKinds,
  getStatuses,
  getRelationKinds,
  type GraphNode,
  type GraphSnapshot,
} from "@/lib/plan-api";
import { layoutGraph, NODE_HEIGHT, NODE_WIDTH } from "@/lib/project-graph";
import { readState, stateKey, writeState } from "@/lib/route-state";

type DocumentNode = Node<
  {
    document: GraphNode;
    direction: "LR" | "TB";
    onSelect: (id: string) => void;
  },
  "document"
>;
interface LayoutState {
  viewport: Viewport;
  positions: Record<string, { x: number; y: number }>;
}
function isLayout(value: unknown): value is LayoutState {
  if (!value || typeof value !== "object") return false;
  const state = value as LayoutState;
  return (
    !!state.viewport &&
    [state.viewport.x, state.viewport.y, state.viewport.zoom].every(
      Number.isFinite
    ) &&
    state.viewport.zoom >= 0.1 &&
    state.viewport.zoom <= 2 &&
    !!state.positions &&
    typeof state.positions === "object" &&
    !Array.isArray(state.positions) &&
    Object.keys(state.positions).length <= 500
  );
}
function DocumentNodeView({ data, selected }: NodeProps<DocumentNode>) {
  useWorkspaceI18n();
  const horizontal = data.direction === "LR";
  return (
    <div
      className="bg-card text-card-foreground rounded-md border shadow-sm"
      style={{ width: NODE_WIDTH, height: NODE_HEIGHT }}
    >
      <Handle
        type="target"
        position={horizontal ? Position.Left : Position.Top}
        isConnectable={false}
      />
      <Button
        variant={selected ? "secondary" : "ghost"}
        className="h-full w-full flex-col items-start justify-center gap-1 px-3 text-left whitespace-normal"
        onClick={() => data.onSelect(data.document.document_id)}
        aria-pressed={selected}
      >
        <span className="text-muted-foreground text-xs">
          {getKinds()[data.document.kind]} ·{" "}
          {getStatuses()[data.document.status]}
        </span>
        <strong className="line-clamp-2 text-sm">{data.document.title}</strong>
        <span className="text-muted-foreground text-xs">
          {data.document.document_id} · r{data.document.revision}
        </span>
      </Button>
      <Handle
        type="source"
        position={horizontal ? Position.Right : Position.Bottom}
        isConnectable={false}
      />
    </div>
  );
}
const nodeTypes = { document: DocumentNodeView };

export default function GraphCanvas({
  snapshot,
  selected,
  direction,
  onSelect,
  projectKey,
  variant,
}: {
  snapshot: GraphSnapshot;
  selected: string | null;
  direction: "LR" | "TB";
  onSelect: (id: string) => void;
  projectKey: string;
  variant: string;
}) {
  const w = useWorkspaceI18n();
  const { lang } = useI18n();
  const key = stateKey(projectKey, "graph-layout", variant + direction);
  const stored = useMemo(
    () =>
      readState<LayoutState | null>(
        localStorage,
        key,
        null,
        (value): value is LayoutState | null => isLayout(value)
      ),
    [key]
  );
  const instance = useRef<ReactFlowInstance<DocumentNode> | null>(null);
  const [ready, setReady] = useState(false);
  const layout = useMemo(() => {
    try {
      return { graph: layoutGraph(snapshot, direction), error: "" };
    } catch (error) {
      return { graph: null, error: errorText(error) };
    }
  }, [snapshot, direction]);
  const positions = useRef(stored?.positions ?? {});
  const onSelectRef = useRef(onSelect);
  onSelectRef.current = onSelect;
  const nodes = useMemo<DocumentNode[]>(
    () =>
      (layout.graph?.nodes ?? []).map((node) => {
        const saved = positions.current[node.document_id];
        const valid =
          saved &&
          Number.isFinite(saved.x) &&
          Number.isFinite(saved.y) &&
          Math.abs(saved.x) < 1000000 &&
          Math.abs(saved.y) < 1000000;
        return {
          id: node.document_id,
          type: "document",
          position: valid ? saved : { x: node.x, y: node.y },
          selected: selected === node.document_id,
          data: {
            document: node,
            direction,
            onSelect: (id) => onSelectRef.current(id),
          },
          width: NODE_WIDTH,
          height: NODE_HEIGHT,
        };
      }),
    [layout.graph, selected, direction]
  );
  const [moving, setMoving, onNodesChange] = useNodesState<DocumentNode>(nodes);
  useEffect(() => setMoving(nodes), [nodes, setMoving]);
  const edges = useMemo(
    () =>
      snapshot.edges.map((edge) => ({
        id: edge.relation_id,
        source: edge.source_id,
        target: edge.target_id,
        label: getRelationKinds(lang)[edge.kind] ?? edge.kind,
        markerEnd: { type: MarkerType.ArrowClosed },
        style: {
          stroke: "var(--muted-foreground)",
          strokeDasharray: edge.active ? undefined : "5 4",
        },
        labelStyle: { fill: "var(--foreground)", fontSize: 11 },
        labelBgStyle: { fill: "var(--background)" },
      })),
    [snapshot.edges, lang]
  );
  function save(viewport: Viewport) {
    const ids = new Set(snapshot.nodes.map((node) => node.document_id));
    const current = Object.fromEntries(
      Object.entries(positions.current).filter(([id]) => ids.has(id))
    );
    writeState(localStorage, key, { viewport, positions: current });
  }
  if (!layout.graph)
    return (
      <Hint error>
        {w("布局失败：")}
        {layout.error}
        {w("。可切换到表格读取关系。")}
      </Hint>
    );
  const viewport = stored?.viewport;
  const validViewport =
    viewport &&
    [viewport.x, viewport.y, viewport.zoom].every(Number.isFinite) &&
    viewport.zoom >= 0.1 &&
    viewport.zoom <= 2;
  return (
    <div
      className="relative h-[min(64vh,680px)] min-h-80 overflow-hidden rounded-md border"
      aria-label={w("关系图画布")}
    >
      <ReactFlow<DocumentNode>
        nodes={moving}
        edges={edges}
        nodeTypes={nodeTypes}
        nodesConnectable={false}
        edgesReconnectable={false}
        deleteKeyCode={null}
        minZoom={0.1}
        maxZoom={2}
        defaultViewport={validViewport ? viewport : undefined}
        fitView={!validViewport}
        onInit={(flow) => {
          instance.current = flow;
          setReady(true);
        }}
        onNodesChange={onNodesChange}
        onNodeDragStop={(_, node) => {
          positions.current[node.id] = node.position;
          if (instance.current) save(instance.current.getViewport());
        }}
        onMoveEnd={(_, viewport) => save(viewport)}
      >
        <Background />
      </ReactFlow>
      <div
        className="bg-background absolute bottom-3 left-3 flex gap-1 rounded-md border p-1"
        aria-label={w("画布操作")}
      >
        <Button
          variant="ghost"
          size="icon"
          aria-label={w("放大")}
          disabled={!ready}
          onClick={() => void instance.current?.zoomIn()}
        >
          <ZoomIn className="size-4" />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          aria-label={w("缩小")}
          disabled={!ready}
          onClick={() => void instance.current?.zoomOut()}
        >
          <ZoomOut className="size-4" />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          aria-label={w("适配全部节点")}
          disabled={!ready}
          onClick={() => void instance.current?.fitView()}
        >
          <Maximize className="size-4" />
        </Button>
      </div>
    </div>
  );
}
