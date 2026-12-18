// The architecture: the C4 diagram for the floor, with what this feature adds,
// changes or removes marked. Open by default where it matters; can fill the screen.
import { useEffect, useMemo, useRef, useState } from "react";
import { Canvas, type CanvasHandle } from "../Canvas";
import { layoutView, type Layout } from "../layout";
import { makePaint } from "../theme";
import type { Level, View, ViewDiff } from "../types";
import { Icon } from "./faces";
import type { Live } from "./FlowApp";

/** Floors where the room looks at the architecture by default. */
export const ARCH_FLOORS: Level[] = ["context", "container", "component"];

type Tagged = { id: string; change?: "added" | "changed" | "removed" | null };

/** The view for a feature: its changes tagged per element; the room's view when the server does not know `feature`. */
/** The elements a feature's open and accepted decisions are about, with every element that contains one. */
export function featureElements(live: Live, feature: number): Set<string> {
  const parent = new Map(
    (live.model?.elements ?? []).map((e) => [e.id, e.parent ?? null] as const),
  );
  const out = new Set<string>();
  const mine = live.decisions.filter(
    (d) =>
      d.feature === feature &&
      d.status !== "rejected" &&
      d.status !== "superseded",
  );
  // The decisions still in play; all of them once everything is built.
  const live_ = mine.filter(
    (d) => d.status === "proposed" || d.status === "accepted",
  );
  for (const d of live_.length ? live_ : mine)
    for (const el of d.elements) {
      let id: string | null | undefined = el;
      while (id && !out.has(id)) (out.add(id), (id = parent.get(id)));
    }
  return out;
}

/** Only what the feature touches: changed nodes, the ends of changed relations, and their parents. The whole view when nothing changed. */
export function focusOnChanges(v: View, about: Set<string> = new Set()): View {
  const d = v.diff ?? { nodes: {}, edges: {} };
  const keep = new Set(
    Object.entries(d.nodes)
      .filter(([, c]) => c.change !== "inside")
      .map(([id]) => id),
  );
  for (const e of v.edges)
    if (d.edges[e.id]) {
      keep.add(e.from);
      keep.add(e.to);
    }
  // Nothing changed in the model yet: the elements the feature's decisions are about.
  if (!keep.size) for (const n of v.nodes) if (about.has(n.id)) keep.add(n.id);
  if (!keep.size) return v;
  for (const n of v.nodes)
    if (keep.has(n.id) && n.boundary) keep.add(n.boundary);
  const nodes = v.nodes.filter((n) => keep.has(n.id));
  if (nodes.length === v.nodes.length) return v;
  const ids = new Set(nodes.map((n) => n.id));
  return {
    ...v,
    key: `${v.key}:focus`,
    nodes,
    edges: v.edges.filter((e) => ids.has(e.from) && ids.has(e.to)),
  };
}

export async function featureView(
  key: string,
  feature?: number,
): Promise<View> {
  const r = await fetch(
    `/api/view?view=${encodeURIComponent(key)}&lens=all&pending=1${feature ? `&feature=${feature}` : ""}`,
  );
  if (!r.ok)
    throw new Error((await r.json().catch(() => ({})))?.error ?? r.statusText);
  const v = (await r.json()) as View & {
    nodes: (View["nodes"][number] & Tagged)[];
    edges: (View["edges"][number] & Tagged)[];
  };
  if (!v.diff) {
    const diff: ViewDiff = { nodes: {}, edges: {} };
    for (const n of v.nodes)
      if (n.change) diff.nodes[n.id] = { change: n.change };
    for (const e of v.edges) if (e.change) diff.edges[e.id] = e.change;
    if (Object.keys(diff.nodes).length || Object.keys(diff.edges).length)
      v.diff = diff;
  }
  return v;
}

export function ArchPanel({
  live,
  start,
  feature,
  expanded,
  onExpand,
  onHide,
}: {
  live: Live;
  start: string | null;
  feature?: number;
  expanded?: boolean;
  onExpand?: () => void;
  onHide: () => void;
}) {
  const [key, setKey] = useState(start ?? "landscape");
  const [view, setView] = useState<View | null>(null);
  const [layout, setLayout] = useState<Layout | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [all, setAll] = useState(false);
  const canvas = useRef<CanvasHandle>(null);
  useEffect(() => {
    if (start) setKey(start);
  }, [start]);
  useEffect(() => {
    if (!live.model) return;
    let cancelled = false;
    featureView(key, feature)
      .then((v) =>
        feature && !all ? focusOnChanges(v, featureElements(live, feature)) : v,
      )
      .then(async (v) => {
        await document.fonts.ready;
        const l = await layoutView(v);
        if (cancelled) return;
        setView(v);
        setLayout(l);
        setError(null);
      })
      .catch((e) => !cancelled && setError(String(e.message ?? e)));
    return () => {
      cancelled = true;
    };
  }, [key, feature, live.model, live.modelVersion, all]);
  // Fit again once the stage has its new size.
  useEffect(() => {
    const ts = [80, 400].map((ms) =>
      setTimeout(() => canvas.current?.fit(false), ms),
    );
    return () => ts.forEach(clearTimeout);
  }, [expanded, layout]);
  const paint = useMemo(
    () =>
      makePaint(live.model, live.model?.contexts?.length ? "context" : "level"),
    [live.model],
  );
  const counts = useMemo(() => {
    const c = { added: 0, changed: 0, removed: 0 };
    for (const n of Object.values(view?.diff?.nodes ?? {}))
      if (n.change in c) c[n.change as keyof typeof c]++;
    for (const e of Object.values(view?.diff?.edges ?? {}))
      if (e in c) c[e as keyof typeof c]++;
    return c;
  }, [view]);
  const changes = counts.added + counts.changed + counts.removed;
  return (
    <div className={`fw-card fw-arch${expanded ? " full" : ""}`}>
      <div className="fw-fhead">
        <b>{view?.title ?? "Architecture"}</b>
        {view?.parentView && (
          <button
            className="fw-quietlink"
            onClick={() => setKey(view.parentView!)}
          >
            <Icon name="up" size={13} /> Up
          </button>
        )}
        <span className="fw-sp" />
        {feature && (
          <button
            className="fw-quietlink"
            onClick={() => setAll(!all)}
            title={all ? "Only what this feature touches" : "The whole view"}
          >
            {all ? "Only this feature" : "Show all"}
          </button>
        )}
        <button
          className="fw-quietlink"
          onClick={() => canvas.current?.fit(true)}
          title="Fit to screen"
        >
          Fit
        </button>
        {onExpand && (
          <button
            className="fw-quietlink"
            onClick={onExpand}
            title={expanded ? "Back to the session (Esc)" : "Fill the screen"}
          >
            {expanded ? "Back" : "Expand"}
          </button>
        )}
        {!expanded && (
          <button className="fw-quietlink" onClick={onHide}>
            Hide
          </button>
        )}
      </div>
      <div className="fw-archstage">
        {error ? (
          <div className="fw-muted fw-empty">No diagram here: {error}</div>
        ) : (
          <Canvas
            ref={canvas}
            layout={layout}
            layoutKey={view?.key}
            viewKey={view?.key ?? key}
            paint={paint}
            selected={selected}
            flow={view?.flow ?? undefined}
            flowStep={0}
            diff={view?.diff}
            onSelect={setSelected}
            onZoom={setKey}
          />
        )}
        {changes > 0 && (
          <div className="fw-archkey">
            {counts.added > 0 && (
              <span>
                <i className="added" /> {counts.added} added
              </span>
            )}
            {counts.changed > 0 && (
              <span>
                <i className="changed" /> {counts.changed} changed
              </span>
            )}
            {counts.removed > 0 && (
              <span>
                <i className="removed" /> {counts.removed} removed
              </span>
            )}
            <span className="fw-muted">by this feature</span>
          </div>
        )}
      </div>
    </div>
  );
}
