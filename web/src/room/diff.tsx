// The Diff tab of the room: what this track changes, at the level of the stage.
// Intake: owner, why and what is required. Context and Container: the C4 view
// with what is added, changed or removed. Component: interfaces and new types.
// Code: the code diff. Artifacts on a node show their own diff.
import { useEffect, useState } from 'react';
import { Canvas } from '../Canvas';
import { api } from '../api';
import { featureView, focusOnChanges } from '../flow/arch';
import { layoutView, type Layout } from '../layout';
import { makePaint } from '../theme';
import type { Decision, Level, Model, Track, TrackArtifact, TrackLevel, View } from '../types';

const paint = makePaint(null, 'plain');

/** What a stage diff needs: the feature to compare with main, the floor, its C4 view, and the intake. */
export interface DiffInput {
  feature?: number;
  level: Level | 'intake';
  view?: string | null;
  intake: { owner: string[]; why: string; what: string[] };
  /** The feature's decisions: they say which elements change when the model does not. */
  decisions?: Decision[];
  model?: Model | null;
}

/** The diff input of a track's stage. */
export function trackDiff(t: Track, level: TrackLevel | 'intake'): DiffInput {
  const epic = t.intake.epic;
  return {
    feature: t.feature,
    level,
    view: level === 'intake' ? null : (t.stages.find((s) => s.level === level)?.view ?? (level === 'context' ? 'landscape' : null)),
    intake: {
      owner: t.participants.filter((p) => /owner/i.test(p.role)).map((p) => p.name),
      why: epic ? epic.body?.trim() || epic.title : '',
      what: [...(epic ? [`${epic.key} ${epic.title}`] : []), ...(t.intake.stories ?? []).map((s) => `${s.key} ${s.title}${s.body ? `: ${s.body}` : ''}`)],
    },
  };
}

export function StageDiff({ input }: { input: DiffInput }) {
  const { level, feature } = input;
  if (level === 'intake' || level === 'idea') return <IntakeDiff intake={input.intake} />;
  if (!feature) return <p className="rm-muted rm-pad">No feature to compare with main.</p>;
  if (level === 'code') return <CodeDiff feature={feature} />;
  if (level === 'domain') return <TermsDiff feature={feature} />;
  return <ModelDiff feature={feature} level={level} view={input.view ?? null} decisions={input.decisions} model={input.model} />;
}

/** The intake: who owns it, why we build it, what is required. New, so all added. */
function IntakeDiff({ intake }: { intake: DiffInput['intake'] }) {
  const rows: [string, string[]][] = [
    ['Owner', intake.owner],
    ['Why', intake.why ? [intake.why] : []],
    ['What is required', intake.what],
  ];
  return (
    <div className="rm-diff rm-pad">
      <p className="rm-muted">The intake against main: a new feature, so everything is added.</p>
      {rows.map(([field, lines]) => (
        <section key={field}>
          <h4>{field}</h4>
          {lines.length ? lines.map((l, i) => <div key={i} className="rm-dl add">+ {l}</div>) : <div className="rm-dl miss">not set yet</div>}
        </section>
      ))}
    </div>
  );
}

/** Domain: terms and bounded contexts the feature adds, changes or removes. */
function TermsDiff({ feature }: { feature: number }) {
  const [d, setD] = useState<import('../api').Diff | null>(null);
  useEffect(() => {
    api.featureDiff(feature, 'main').then((x) => setD(x.architecture.diff), () => setD(null));
  }, [feature]);
  if (!d) return <p className="rm-muted rm-pad">Loading…</p>;
  const part = (title: string, sec: import('../api').DiffSection) => (
    <section key={title}>
      <h4>{title}</h4>
      {!sec.added.length && !sec.changed.length && !sec.removed.length && <p className="rm-muted">No changes.</p>}
      {sec.added.map((i) => <div key={i.id} className="rm-dl add">+ {i.name}</div>)}
      {sec.changed.map((i) => (
        <div key={i.id} className="rm-dl chg">
          ~ {i.name}
          {i.fields?.length ? <span className="rm-muted"> ({i.fields.join(', ')})</span> : null}
        </div>
      ))}
      {sec.removed.map((i) => <div key={i.id} className="rm-dl del">− {i.name}</div>)}
    </section>
  );
  return (
    <div className="rm-diff rm-pad">
      <p className="rm-muted">The language against main.</p>
      {part('Terms', d.terms)}
      {part('Bounded contexts', d.contexts)}
    </div>
  );
}

/** Decisions that record that nothing changes. */
const NO_CHANGE = /\b(no (component |code |container )?changes?|unchanged|has no components|keeps (its|no) (components|containers))\b/i;

/** A clause that says something stays as it is. */
const STAYS = /\b(stays?|keeps?|unchanged|no change)\b/i;

/** Which of a feature's decisions alter each element, counting an element's descendants as part of it. */
function decisionsByElement(ds: Decision[], model: Model | null | undefined): Map<string, Decision[]> {
  const parent = new Map((model?.elements ?? []).map((e) => [e.id, e.parent ?? null] as const));
  const out = new Map<string, Decision[]>();
  const name = new Map((model?.elements ?? []).map((e) => [e.id, e.name.toLowerCase()] as const));
  for (const d of ds)
    for (const el of d.elements) {
      // "…; Chat agent and landscape stay as they are": the clause naming it says it stays.
      const n = name.get(el);
      if (n && d.title.toLowerCase().split(/[;,]/).some((c) => c.includes(n) && STAYS.test(c))) continue;
      const seen = new Set<string>();
      for (let id: string | null | undefined = el; id && !seen.has(id); id = parent.get(id)) {
        seen.add(id);
        const list = out.get(id) ?? [];
        if (!list.includes(d)) out.set(id, [...list, d]);
      }
    }
  return out;
}

/** Context, Container and Component: the C4 view with what changes marked, and per element what alters it. */
function ModelDiff({ feature, level, view: key, decisions = [], model }: { feature: number; level: Level; view: string | null; decisions?: Decision[]; model?: Model | null }) {
  const [view, setView] = useState<View | null>(null);
  const [layout, setLayout] = useState<Layout | null>(null);
  const [error, setError] = useState('');
  const [types, setTypes] = useState<string[]>([]);
  // Decisions still in play first; built ones count too, the diff is against main.
  // ponytail: a title check for "no change" decisions; a field on the decision if this misfires.
  // Only this floor's decisions: a code change is not a container change.
  const ds = decisions.filter((d) => d.level === level && d.status !== 'rejected' && d.status !== 'superseded' && !NO_CHANGE.test(d.title));
  const byEl = decisionsByElement(ds, model);
  const byKey = [...byEl.keys()].sort().join(',');
  useEffect(() => {
    if (!key) return;
    let cancelled = false;
    featureView(key, feature)
      .then((v) => {
        // The model diff when there is one; else the elements the feature's decisions alter, marked changed.
        const marked = v.diff && Object.values(v.diff.nodes).some((c) => c.change !== 'inside');
        if (marked) return focusOnChanges(v);
        const nodes: NonNullable<View['diff']>['nodes'] = {};
        // A box drawn around others is not changed itself: its contents are.
        const boxes = new Set(v.nodes.map((n) => n.boundary).filter((b): b is string => !!b));
        for (const n of v.nodes) if (byEl.has(n.id) && !boxes.has(n.id)) nodes[n.id] = { change: 'changed' };
        return focusOnChanges({ ...v, diff: { nodes, edges: v.diff?.edges ?? {} } });
      })
      .then(async (v) => {
        await document.fonts.ready;
        const l = await layoutView(v);
        if (!cancelled) (setView(v), setLayout(l), setError(''));
      })
      .catch((e) => !cancelled && setError(String(e.message ?? e)));
    if (level === 'component')
      api.featureDiff(feature, 'main').then((d) => !cancelled && setTypes(newTypes(d.code.diff)), () => {});
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, feature, level, byKey]);
  if (!key) return <p className="rm-muted rm-pad">No view chosen for this stage yet.</p>;
  if (error) return <p className="rm-error rm-pad">{error}</p>;
  if (!view) return <p className="rm-muted rm-pad">Loading…</p>;
  const name = (id: string) => view.nodes.find((n) => n.id === id)?.name ?? id;
  const kind = (id: string) => view.nodes.find((n) => n.id === id)?.kind ?? '';
  const nodes = Object.entries(view.diff?.nodes ?? {}).filter(([, c]) => c.change !== 'inside');
  const edges = Object.entries(view.diff?.edges ?? {}).filter(([, c]) => c !== 'inside');
  const edge = (id: string) => view.edges.find((e) => e.id === id);
  const order = (d: Decision) => (d.status === 'proposed' || d.status === 'accepted' ? 0 : 1);
  if (!nodes.length && !edges.length)
    return (
      <div className="rm-diff rm-pad">
        <div className="rm-dhead">
          <b>Nothing changes at this level</b>
        </div>
        <p className="rm-muted">The model is the same as on main, and no decision on this floor changes an element of {view.title ?? key}.</p>
        {level === 'component' && types.length > 0 && (
          <>
            <h4>New types in the code</h4>
            {types.map((t) => (
              <div key={t} className="rm-dl add">
                + {t}
              </div>
            ))}
          </>
        )}
      </div>
    );
  return (
    <div className="rm-diffsplit">
      <div className="rm-diffcanvas">
        <Canvas layout={layout} layoutKey={view.key} viewKey={view.key} paint={paint} selected={null} flowStep={0} diff={view.diff} onSelect={() => {}} onZoom={() => {}} />
      </div>
      <div className="rm-diff rm-pad">
        <div className="rm-dhead">
          {nodes.length || edges.length ? (
            <>
              <b>
                {nodes.length} {nodes.length === 1 ? 'element changes' : 'elements change'}
                {edges.length ? `, ${edges.length} ${edges.length === 1 ? 'relation' : 'relations'}` : ''}
              </b>
              <span className="rm-muted"> in {view.title ?? key}</span>
            </>
          ) : (
            <b>Nothing changes in {view.title ?? key}</b>
          )}
        </div>
        {nodes.map(([id, c]) => {
          const why = (byEl.get(id) ?? []).slice().sort((a, b) => order(a) - order(b));
          return (
            <section key={id} className={`rm-dnode ${mark(c.change)}`}>
              <div className="rm-dname">
                <span className="rm-dsign">{sign(c.change)}</span> {name(id)} <span className="rm-muted">{kind(id)}</span>
                <span className="rm-dtag">{c.change}</span>
              </div>
              {c.fields?.map((f) => (
                <div key={f.field} className="rm-dfield">
                  {f.field}: <del>{f.old ?? '—'}</del> → <ins>{f.new ?? '—'}</ins>
                </div>
              ))}
              {why.slice(0, 4).map((d) => (
                <div key={d.number} className="rm-dwhy">
                  <span className="rm-dnum">DR {d.number}</span> {d.title}
                  {d.status !== 'implemented' && <span className="rm-muted"> · {d.status}</span>}
                </div>
              ))}
              {why.length > 4 && <div className="rm-muted rm-dwhy">and {why.length - 4} more decisions</div>}
            </section>
          );
        })}
        {edges.length > 0 && <h4>{level === 'component' ? 'Interfaces' : 'Relations'}</h4>}
        {edges.map(([id, c]) => {
          const e = edge(id);
          return (
            <div key={id} className={`rm-dl ${mark(c)}`}>
              {sign(c)} {name(e?.from ?? '')} → {name(e?.to ?? '')}
              {e?.label ? `: ${e.label}` : ''}
              {e?.technology ? ` [${e.technology}]` : ''}
            </div>
          );
        })}
        {level === 'component' && types.length > 0 && (
          <>
            <h4>New types in the code</h4>
            {types.map((t) => (
              <div key={t} className="rm-dl add">
                + {t}
              </div>
            ))}
          </>
        )}
      </div>
    </div>
  );
}

const mark = (c: string) => (c === 'added' ? 'add' : c === 'removed' ? 'del' : 'chg');
const sign = (c: string) => (c === 'added' ? '+' : c === 'removed' ? '−' : '~');

/** Type declarations the diff adds: Rust, TypeScript, Python and the like. */
export function newTypes(diff: string): string[] {
  const re = /^\+\s*(?:export\s+)?(?:pub(?:\([^)]*\))?\s+)?(?:interface|type|enum|struct|class|trait)\s+([A-Z]\w*)/;
  return [...new Set(diff.split('\n').flatMap((l) => (l.startsWith('+++') ? [] : (l.match(re)?.[1] ?? []))))];
}

/** A unified diff split per file. */
export function byFile(diff: string): { file: string; lines: string[] }[] {
  const out: { file: string; lines: string[] }[] = [];
  for (const l of diff.split('\n')) {
    const m = l.match(/^diff --git a\/(\S+) b\/(\S+)/);
    if (m) out.push({ file: m[2], lines: [] });
    else if (out.length && !/^(index |--- |\+\+\+ |new file|deleted file)/.test(l)) out.at(-1)!.lines.push(l);
  }
  return out;
}

function Patch({ lines }: { lines: string[] }) {
  return (
    <pre className="rm-patch">
      {lines.map((l, i) => (
        <div key={i} className={l.startsWith('+') ? 'add' : l.startsWith('-') ? 'del' : l.startsWith('@@') ? 'hunk' : ''}>
          {l || ' '}
        </div>
      ))}
    </pre>
  );
}

function CodeDiff({ feature }: { feature: number }) {
  const [files, setFiles] = useState<{ file: string; lines: string[] }[] | null>(null);
  const [from, setFrom] = useState('');
  useEffect(() => {
    api.featureDiff(feature, 'main').then((d) => (setFiles(byFile(d.code.diff)), setFrom(d.code.from)), () => setFiles([]));
  }, [feature]);
  if (!files) return <p className="rm-muted rm-pad">Loading the code diff…</p>;
  if (!files.length) return <p className="rm-muted rm-pad">No code changes yet.</p>;
  return (
    <div className="rm-diff rm-pad">
      <p className="rm-muted">
        {files.length} files changed{from ? `, ${from}` : ''}.
      </p>
      {files.map((f) => (
        <details key={f.file} open={files.length <= 6}>
          <summary>
            <code>{f.file}</code> <span className="rm-dcount add">+{f.lines.filter((l) => l.startsWith('+')).length}</span>{' '}
            <span className="rm-dcount del">−{f.lines.filter((l) => l.startsWith('-')).length}</span>
          </summary>
          <Patch lines={f.lines} />
        </details>
      ))}
    </div>
  );
}

/** An artifact's own diff: a patch it carries, its file in the code diff, or before and after images. */
export function ArtifactDiff({ a, feature }: { a: TrackArtifact; feature?: number }) {
  const [lines, setLines] = useState<string[] | null>(null);
  const patch = /^(diff --git|@@ |--- )/m.test(a.source);
  useEffect(() => {
    if (patch || !feature || !['code-diff', 'erd-diff', 'other'].includes(a.kind)) return;
    api.featureDiff(feature, 'main').then((d) => setLines(byFile(d.code.diff).find((f) => f.file === a.source || f.file.endsWith(`/${a.source}`))?.lines ?? []), () => setLines([]));
  }, [a.source, a.kind, feature, patch]);
  const img = (s: string) => /^(https?:|\/|data:)/.test(s);
  if (a.kind === 'screenshot' || a.kind === 'video') {
    if (a.before && img(a.before) && img(a.source))
      return (
        <div className="rm-beforeafter">
          <figure>
            <img src={a.before} alt={`${a.title}, before`} />
            <figcaption>Before</figcaption>
          </figure>
          <figure>
            <img src={a.source} alt={`${a.title}, after`} />
            <figcaption>After</figcaption>
          </figure>
        </div>
      );
    return img(a.source) ? <img className="rm-shot" src={a.source} alt={a.title} /> : <code className="rm-source">{a.source}</code>;
  }
  if (patch) return <Patch lines={a.source.split('\n')} />;
  if (lines?.length) return <Patch lines={lines} />;
  return (
    <>
      <code className="rm-source">{a.source}</code>
      {lines && <p className="rm-muted">No change to this file in the feature's code yet.</p>}
    </>
  );
}
