import { useEffect, useMemo, useRef, useState } from 'react';
import { Canvas } from '../Canvas';
import { Sequence } from '../Sequence';
import { api, connect } from '../api';
import { RoomChat } from '../room';
import { startVoice, type VoiceSession } from '../voice';
import { layoutView, type Layout } from '../layout';
import { makePaint } from '../theme';
import type { Model, Segment, Settings, View } from '../types';
import { GATES, STAGES, TRACK, type Artifact, type GateKey, type StageKey, type Stance, type Track } from './fixture';
import './room.css';

const paint = makePaint(null, 'plain');
const stageIndex = (k: StageKey) => STAGES.findIndex((s) => s.key === k);

/** The room prototype: one stage of one track. Local state only. */
export function Room({ stage: stageKey }: { stage: StageKey }) {
  const [track, setTrack] = useState<Track>(() => structuredClone(TRACK));
  // What each proxy said per stage; stages already passed were asked before.
  const [stance, setStance] = useState<Record<string, Stance>>(() => {
    const out: Record<string, Stance> = {};
    for (const s of TRACK.stages)
      for (const p of TRACK.participants) out[`${s.key}:${p.id}`] = s.gates.stakeholders === 'passed' ? p.answers[s.key]?.stance ?? 'out' : 'unasked';
    return out;
  });
  const [delegated, setDelegated] = useState<StageKey[]>([]);
  const [mode, setMode] = useState<'boxes' | 'sequence'>('boxes');
  const [selected, setSelected] = useState<string | null>(null);
  const [showTranscript, setShowTranscript] = useState(false);
  const [showIntake, setShowIntake] = useState(false);
  const [asking, setAsking] = useState(false);
  // The live room session: the same transcript, voice and Claude agent as the main screen.
  const [settings, setSettings] = useState<Settings | null>(null);
  const [transcript, setTranscript] = useState<Segment[]>([]);
  const [thinking, setThinking] = useState(false);
  const [voice, setVoice] = useState('idle');
  const [level, setLevel] = useState(0);
  const mic = useRef<VoiceSession | null>(null);
  useEffect(() => {
    const ws = connect((m) => {
      if (m.type === 'hello') (setSettings(m.settings), setTranscript(m.transcript));
      else if (m.type === 'segment') setTranscript((t) => [...t.slice(-299), m.segment]);
      else if (m.type === 'transcript') setTranscript(m.transcript);
      else if (m.type === 'thinking') setThinking(m.on);
    }, () => {});
    return () => (ws.close(), mic.current?.stop());
  }, []);
  const join = async () => {
    if (mic.current) {
      mic.current.stop();
      mic.current = null;
      setVoice('idle');
      setLevel(0);
      return;
    }
    if (!settings) return;
    try {
      mic.current = await startVoice(settings.voiceUrl, 'Room', 'room', {
        onLevel: setLevel,
        onStatus: (st, d) => setVoice(d ? `${st}: ${d}` : st),
        onMessage: (m) => m.type === 'error' && setVoice(`error: ${m.error}`),
      });
    } catch (e) {
      setVoice(`error: ${e instanceof Error ? e.message : e}`);
    }
  };
  const lastReply = [...transcript].reverse().find((t) => t.source === 'speculos');
  const lastHeard = [...transcript].reverse().find((t) => t.source !== 'speculos' && !t.source.startsWith('agent:') && !t.tool);
  const [view, setView] = useState<View | null>(null);
  const [layout, setLayout] = useState<Layout | null>(null);

  const stage = track.stages.find((s) => s.key === stageKey)!;
  const prev = track.stages[stageIndex(stageKey) - 1];
  const next = track.stages[stageIndex(stageKey) + 1];
  const go = (k: StageKey) => (location.hash = `/room/${track.id}/${k}`);

  // The stage's part of its view, laid out by the real canvas.
  useEffect(() => {
    let cancelled = false;
    setSelected(null);
    api.view(stage.view, 'all').then(async (v) => {
      const keep = new Set(stage.nodes);
      const nodes = v.nodes.filter((n) => keep.has(n.id) || v.nodes.some((c) => keep.has(c.id) && c.boundary === n.id));
      const ids = new Set(nodes.map((n) => n.id));
      const part = { ...v, key: `room:${stageKey}`, nodes, edges: v.edges.filter((e) => ids.has(e.from) && ids.has(e.to)), diff: undefined };
      await document.fonts.ready;
      const l = await layoutView(part);
      if (!cancelled) (setView(part), setLayout(l));
    });
    return () => {
      cancelled = true;
    };
  }, [stageKey, stage.view, stage.nodes]);

  const gate = (g: GateKey) => stage.gates[g];
  const setGates = (f: (g: Record<GateKey, string>) => void) =>
    setTrack((t) => {
      const c = structuredClone(t);
      f(c.stages.find((s) => s.key === stageKey)!.gates);
      return c;
    });
  const pass = (g: GateKey) =>
    setGates((gs) => {
      gs[g] = 'passed';
      const i = GATES.findIndex((x) => x.key === g);
      if (GATES[i + 1] && gs[GATES[i + 1].key] === 'open') gs[GATES[i + 1].key] = 'active';
    });

  const ask = () => {
    setAsking(true);
    setGates((gs) => void (gs.stakeholders = 'active'));
    track.participants.forEach((p, i) =>
      setTimeout(() => {
        setStance((s) => ({ ...s, [`${stageKey}:${p.id}`]: p.answers[stageKey]?.stance ?? 'out' }));
        if (i === track.participants.length - 1) setAsking(false);
      }, 350 * (i + 1)),
    );
  };

  const decide = (id: string, status: 'accepted' | 'rejected' | 'agents') =>
    setTrack((t) => ({ ...t, decisions: t.decisions.map((d) => (d.id === id ? { ...d, status } : d)) }));
  const promote = (id: string) => setTrack((t) => ({ ...t, decisions: t.decisions.map((d) => (d.id === id ? { ...d, adr: !d.adr } : d)) }));

  const here = track.decisions.filter((d) => d.stage === stageKey);
  const adrs = track.decisions.filter((d) => d.adr);
  const allPassed = GATES.every((g) => gate(g.key) === 'passed');
  const open = here.filter((d) => d.status === 'proposed');
  // An artifact made to unblock a decision appears once agents were asked to build it.
  const artifacts = track.artifacts.filter((a) => !a.unblocks || track.decisions.find((d) => d.id === a.unblocks)?.status !== 'proposed');
  const artifactsOn = useMemo(() => {
    const m = new Map<string, Artifact[]>();
    for (const a of artifacts) if (stage.nodes.includes(a.node)) m.set(a.node, [...(m.get(a.node) ?? []), a]);
    return m;
  }, [artifacts, stage.nodes]);
  const name = (id: string) => view?.nodes.find((n) => n.id === id)?.name ?? id;

  const taking = track.participants.filter((p) => stance[`${stageKey}:${p.id}`] === 'in');

  // What the moderator says now.
  const moderator = (() => {
    if (gate('stakeholders') !== 'passed')
      return asking
        ? 'Asking every proxy whether it takes part…'
        : gate('stakeholders') === 'active'
          ? `Everyone answered: ${taking.length} take part. Pass the gate?`
          : `I will give each proxy the ${prev ? `${prev.key} spec` : 'intake'} and ask whether it takes part.`;
    if (gate('proposals') !== 'passed') return 'Who takes part: which decisions does this stage need?';
    if (open.length > 0)
      return `${open.length} decision${open.length > 1 ? 's' : ''} still open: ${open.map((d) => d.id).join(', ')}.${stage.uncertain ? ' Too uncertain? Hand the next stages to agents to build something to decide on.' : ''}`;
    if (gate('decisions') !== 'passed') return 'All decisions are made. Close the gate?';
    if (gate('spec') !== 'passed') return 'Shall I write the spec for this stage from the decisions?';
    return next ? `All gates passed. Go to the ${next.key} stage?` : 'All gates passed. The track is ready for review.';
  })();


  return (
    <div className="rm">
      <header className="rm-top">
        <a className="rm-back" href="#/" title="Back to SpeculOS">speculOS</a>
        <button className="rm-track" onClick={() => setShowIntake(!showIntake)} title="Show the intake">
          <span className="rm-key">{track.intake.epic.key}</span> {track.title}
        </button>
        <ol className="rm-stages">
          {STAGES.map((s) => {
            const st = track.stages.find((x) => x.key === s.key)!;
            const done = GATES.every((g) => st.gates[g.key] === 'passed');
            return (
              <li key={s.key}>
                <button className={`${s.key === stageKey ? 'here' : ''}${done ? ' done' : ''}`} onClick={() => go(s.key)} aria-current={s.key === stageKey ? 'step' : undefined}>
                  {done ? '✓ ' : ''}
                  {s.label}
                  {delegated.includes(s.key) && <span className="rm-agents">agents</span>}
                </button>
              </li>
            );
          })}
        </ol>
      </header>

      {showIntake && (
        <div className="rm-intake">
          {[track.intake.epic, track.intake.story].map((x) => (
            <div key={x.key}>
              <span className="rm-key">{x.key}</span> <b>{x.title}</b>
              <p>{x.body}</p>
            </div>
          ))}
          {track.stages.filter((s) => s.spec).map((s) => (
            <div key={s.key}>
              <span className="rm-key">spec</span> <b>{s.key}</b>
              <p>{s.spec}</p>
            </div>
          ))}
        </div>
      )}

      <main className="rm-stage">
        <div className="rm-stage-head">
          <div className="rm-modes" role="group" aria-label="Diagram">
            <button aria-pressed={mode === 'boxes'} onClick={() => setMode('boxes')}>Boxes</button>
            <button aria-pressed={mode === 'sequence'} onClick={() => setMode('sequence')}>Sequence</button>
          </div>
          {artifactsOn.size > 0 && (
            <div className="rm-art-chips">
              Artifacts:
              {[...artifactsOn].map(([node, list]) => (
                <button key={node} className={selected === node ? 'on' : ''} onClick={() => setSelected(selected === node ? null : node)}>
                  {name(node)} <span>{list.length}</span>
                </button>
              ))}
            </div>
          )}
        </div>
        {mode === 'boxes' ? (
          <Canvas layout={layout} layoutKey={view?.key} viewKey={`room:${stageKey}`} paint={paint} selected={selected} flowStep={0} onSelect={setSelected} onZoom={() => {}} />
        ) : (
          view && (
            <div className="rm-seq">
              <Sequence
                steps={stage.steps.map((s, i) => ({ index: i + 1, from: s.from, to: s.to, label: s.label }))}
                nodes={view.nodes}
                model={{ elements: [] } as unknown as Model}
                paint={paint}
                step={0}
                selected={selected}
                onStep={() => {}}
                onSelect={setSelected}
              />
            </div>
          )
        )}
        {selected && (
          <aside className="rm-drawer">
            <div className="rm-drawer-head">
              <b>{name(selected)}</b>
              <button onClick={() => setSelected(null)} aria-label="Close">×</button>
            </div>
            {artifacts.filter((a) => a.node === selected).length === 0 && <p className="rm-muted">No artifacts for this node yet.</p>}
            {artifacts
              .filter((a) => a.node === selected)
              .map((a) => (
                <ArtifactCard key={a.id} a={a} />
              ))}
          </aside>
        )}
      </main>

      <aside className="rm-side">
        <section>
          <h3>Gates</h3>
          <ol className="rm-gates">
            {GATES.map((g) => (
              <li key={g.key} className={gate(g.key)}>
                <span className="rm-dot" aria-hidden="true" />
                <div>
                  <b>{g.label}</b>
                  <p>
                    {g.key === 'stakeholders' && gate(g.key) !== 'open'
                      ? `${taking.length} take part: ${taking.map((p) => p.name).join(', ') || 'nobody yet'}`
                      : g.key === 'decisions' && gate(g.key) !== 'open'
                        ? `${here.length - open.length} of ${here.length} made`
                        : g.key === 'spec' && stage.spec
                          ? stage.spec
                          : g.hint}
                  </p>
                  {gate(g.key) === 'open' && g.key === 'stakeholders' && <button className="rm-btn" onClick={ask}>Ask the proxies</button>}
                  {gate(g.key) === 'active' && !(g.key === 'stakeholders' && asking) && !(g.key === 'decisions' && open.length > 0) && (
                    <button className="rm-btn" onClick={() => pass(g.key)}>Pass gate</button>
                  )}
                </div>
              </li>
            ))}
          </ol>
          <div className="rm-moderator">
            <b>Moderator</b> {moderator}
            {allPassed && next && <button className="rm-btn primary" onClick={() => go(next.key)}>Go to {next.key}</button>}
            {!allPassed && open.length > 0 && stage.uncertain && next && (
              <button
                className="rm-btn"
                onClick={() => {
                  setDelegated(STAGES.slice(stageIndex(stageKey) + 1).map((s) => s.key));
                  open.forEach((d) => decide(d.id, 'agents'));
                }}
              >
                Let agents continue
              </button>
            )}
          </div>
          {stage.uncertain && gate('decisions') !== 'passed' && (
            <ul className="rm-uncertain">
              {stage.uncertain.map((u) => (
                <li key={u}>{u}</li>
              ))}
            </ul>
          )}
        </section>

        <section>
          <h3>This stage</h3>
          {here.length === 0 && <p className="rm-muted">No decisions proposed yet.</p>}
          {here.map((d) => (
            <div key={d.id} className={`rm-dr ${d.status}`}>
              <div>
                <span className="rm-key">{d.id}</span> {d.title}
              </div>
              <div className="rm-dr-meta">
                {d.by} · {d.status === 'agents' ? 'handed to agents' : d.status}
                {d.adr && <span className="rm-adr">ADR</span>}
              </div>
              <div className="rm-dr-acts">
                {d.status === 'proposed' && (
                  <>
                    <button onClick={() => decide(d.id, 'accepted')}>Accept</button>
                    <button onClick={() => decide(d.id, 'rejected')}>Reject</button>
                  </>
                )}
                {d.status === 'accepted' && <button onClick={() => promote(d.id)}>{d.adr ? 'Not an ADR' : 'Promote to ADR'}</button>}
              </div>
            </div>
          ))}
        </section>

        <section>
          <h3>Architecture decisions</h3>
          {adrs.map((d) => (
            <div key={d.id} className="rm-dr adr">
              <span className="rm-key">{d.id}</span> {d.title}
              <div className="rm-dr-meta">from the {d.stage} stage</div>
            </div>
          ))}
        </section>
      </aside>

      <footer className="rm-people">
        <div className="rm-table">
          <div className="rm-tabletop" aria-hidden="true" />
          {seating(track.participants).map((p, i, all) => {
            const s = stance[`${stageKey}:${p.id}`];
            const why = s !== 'unasked' ? p.answers[stageKey]?.why : 'Not asked yet';
            // Seats on the upper half of an ellipse around the table, left to right.
            const a = Math.PI - ((i + 0.5) * Math.PI) / all.length;
            return (
              <div
                key={p.id}
                className={`rm-person ${p.kind} ${s}`}
                style={{ left: `${50 + 40 * Math.cos(a)}%`, bottom: `${8 + 100 * Math.sin(a)}px` }}
                title={`${p.name}, ${p.role}. ${why ?? ''}`}
              >
                <span className="rm-avatar">{p.kind === 'agent' ? '◆' : p.name[0]}</span>
                <span className="rm-pname">{p.name}</span>
                <span className="rm-pstate">{s === 'in' ? 'takes part' : s === 'out' ? 'not needed' : '…'}</span>
              </div>
            );
          })}
        </div>
        <div className="rm-controls">
        <div className="rm-live">
          {thinking ? (
            <span className="rm-muted">Agent is thinking…</span>
          ) : lastReply ? (
            <span title={lastReply.text}><b>Agent:</b> {lastReply.text}</span>
          ) : lastHeard ? (
            <span className="rm-muted" title={lastHeard.text}>{lastHeard.speaker}: {lastHeard.text}</span>
          ) : null}
        </div>
        <button className={`rm-btn rm-join${mic.current ? ' live' : ''}`} onClick={join} disabled={!settings} title={voice === 'idle' ? 'Listen with this microphone (ElevenLabs Scribe)' : voice}>
          <span className="rm-meter" style={{ transform: `scaleY(${Math.min(1, level * 8)})` }} />
          {mic.current ? (voice === 'live' ? 'Listening' : voice) : 'Join'}
        </button>
        <button className="rm-btn rm-transcript-btn" onClick={() => setShowTranscript(!showTranscript)} aria-expanded={showTranscript}>
          Transcript
        </button>
        </div>
      </footer>

      {showTranscript && (
        <div className="rm-transcript" role="dialog" aria-label="Transcript">
          <div className="rm-drawer-head">
            <b>Transcript</b> <span className="rm-muted">ElevenLabs Scribe, live</span>
            <button onClick={() => setShowTranscript(false)} aria-label="Close">×</button>
          </div>
          <RoomChat transcript={transcript} name="Room" />
        </div>
      )}
    </div>
  );
}

function ArtifactCard({ a }: { a: Artifact }) {
  return (
    <div className="rm-art">
      <div className="rm-art-head">
        <span className="rm-kind">{a.kind === 'erd' ? 'ERD diff' : a.kind === 'diff' ? 'code diff' : a.kind}</span>
        <b>{a.title}</b>
      </div>
      {a.kind === 'screenshot' && (
        <svg viewBox="0 0 320 180" className="rm-shot" role="img" aria-label={a.title}>
          <rect width="320" height="180" rx="6" fill="var(--panel-2)" />
          <rect x="12" y="12" width="190" height="156" rx="4" fill="var(--line)" />
          <rect x="212" y="12" width="96" height="70" rx="4" fill="var(--line-2)" />
          <rect x="212" y="90" width="96" height="78" rx="4" fill="var(--line-2)" />
          <rect x="60" y="60" width="80" height="44" rx="4" fill="none" stroke="var(--accent)" strokeWidth="2" />
        </svg>
      )}
      {a.kind === 'video' && <div className="rm-video">▶ 0:12</div>}
      {a.body && a.kind !== 'screenshot' && (
        <pre className="rm-pre">
          {a.body.split('\n').map((l, i) => (
            <div key={i} className={l.startsWith('+') ? 'add' : l.startsWith('-') ? 'del' : l.startsWith('@@') ? 'hunk' : ''}>
              {l || ' '}
            </div>
          ))}
        </pre>
      )}
      <div className="rm-dr-meta">
        {a.by}
        {a.unblocks && ` · unblocks ${a.unblocks}`}
      </div>
    </div>
  );
}

/** The moderator sits at the head of the table, the others split around it. */
function seating<T extends { id: string }>(ps: T[]): T[] {
  const head = ps.find((p) => p.id === 'moderator');
  const rest = ps.filter((p) => p !== head);
  if (!head) return rest;
  const mid = Math.ceil(rest.length / 2);
  return [...rest.slice(0, mid), head, ...rest.slice(mid)];
}
