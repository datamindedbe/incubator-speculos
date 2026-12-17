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
import type { Level, Track, TrackArtifact, TrackLevel, View } from '../types';

const paint = makePaint(null, 'plain');

/** What a stage diff needs: the feature to compare with main, the floor, its C4 view, and the intake. */
export interface DiffInput {
  feature?: number;
  level: Level | 'intake';
  view?: string | null;
  intake: { owner: string[]; why: string; what: string[] };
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
  return <ModelDiff feature={feature} level={level} view={input.view ?? null} />;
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

/** Context and Container: the C4 view with changes marked. Component: its interfaces and new types. */
function ModelDiff({ feature, level, view: key }: { feature: number; level: Level; view: string | null }) {
  const [view, setView] = useState<View | null>(null);
  const [layout, setLayout] = useState<Layout | null>(null);
  const [error, setError] = useState('');
  const [types, setTypes] = useState<string[]>([]);
  useEffect(() => {
    if (!key) return;
    let cancelled = false;
    featureView(key, feature)
      .then(focusOnChanges)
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
  }, [key, feature, level]);
  if (!key) return <p className="rm-muted rm-pad">No view chosen for this stage yet.</p>;
  if (error) return <p className="rm-error rm-pad">{error}</p>;
  const name = (id: string) => view?.nodes.find((n) => n.id === id)?.name ?? id;
  const nodes = Object.entries(view?.diff?.nodes ?? {}).filter(([, c]) => c.change !== 'inside');
  const edges = Object.entries(view?.diff?.edges ?? {}).filter(([, c]) => c !== 'inside');
  const edge = (id: string) => view?.edges.find((e) => e.id === id);
  const none = !nodes.length && !edges.length;
  return (
    <div className="rm-diffsplit">
      {level !== 'component' && (
        <div className="rm-diffcanvas">
          <Canvas layout={layout} layoutKey={view?.key} viewKey={view?.key ?? key} paint={paint} selected={null} flowStep={0} diff={view?.diff} onSelect={() => {}} onZoom={() => {}} />
        </div>
      )}
      <div className="rm-diff rm-pad">
        <p className="rm-muted">{view?.title ?? key} against main.</p>
        {none && <p>No changes at this stage.</p>}
        {level === 'component' ? (
          <>
            <h4>Interfaces</h4>
            {edges.length ? (
              edges.map(([id, c]) => {
                const e = edge(id);
                return (
                  <div key={id} className={`rm-dl ${mark(c)}`}>
                    {sign(c)} {name(e?.from ?? '')} → {name(e?.to ?? '')}: {e?.label ?? 'uses'}
                    {e?.technology ? ` [${e.technology}]` : ''}
                  </div>
                );
              })
            ) : (
              <p className="rm-muted">No interface changes.</p>
            )}
            <h4>Components</h4>
            {nodes.map(([id, c]) => (
              <NodeLine key={id} name={name(id)} c={c} />
            ))}
            <h4>New types</h4>
            {types.length ? types.map((t) => <div key={t} className="rm-dl add">+ {t}</div>) : <p className="rm-muted">None in the code yet.</p>}
          </>
        ) : (
          <>
            {nodes.map(([id, c]) => (
              <NodeLine key={id} name={name(id)} c={c} />
            ))}
            {edges.map(([id, c]) => {
              const e = edge(id);
              return (
                <div key={id} className={`rm-dl ${mark(c)}`}>
                  {sign(c)} {name(e?.from ?? '')} → {name(e?.to ?? '')}
                  {e?.label ? `: ${e.label}` : ''}
                </div>
              );
            })}
          </>
        )}
      </div>
    </div>
  );
}

function NodeLine({ name, c }: { name: string; c: { change: string; fields?: { field: string; old?: string | null; new?: string | null }[] } }) {
  return (
    <div className={`rm-dl ${mark(c.change)}`}>
      {sign(c.change)} {name}
      {c.fields?.map((f) => (
        <div key={f.field} className="rm-dfield">
          {f.field}: <del>{f.old ?? '—'}</del> → <ins>{f.new ?? '—'}</ins>
        </div>
      ))}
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
        {files.length} files changed{from ? `, in ${from}` : ''}.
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
