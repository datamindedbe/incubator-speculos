import { ModFace } from '../flow/faces';
import { useEffect, useRef, useState } from 'react';
import { Canvas } from '../Canvas';
import { Sequence } from '../Sequence';
import { api, connect, setRoomFeature } from '../api';
import { layoutView, type Layout } from '../layout';
import { RoomChat } from '../room';
import { makePaint } from '../theme';
import type { GateKind, Model, Segment, Settings, StageRecord, Track, TrackArtifact, TrackLevel, View } from '../types';
import { startVoice, type VoiceSession } from '../voice';
import { seedExample } from './fixture';
import { ArtifactDiff, StageDiff, trackDiff } from './diff';
import './room.css';

const paint = makePaint(null, 'plain');
const LEVELS: TrackLevel[] = ['context', 'container', 'component', 'code'];
const GATE_LABEL: Record<GateKind, string> = { stakeholders: 'Stakeholders', proposals: 'Proposed decisions', decisions: 'Decisions made', spec: 'Spec' };
const cap = (s: string) => s[0].toUpperCase() + s.slice(1);

/** A room: one stage of one track, on the server's real track data. */
export function Room({ track: wanted, stage: asked }: { track: number; stage?: TrackLevel | 'intake' }) {
  // The intake is shown as the first step; its gates are the context stage's.
  const intake = asked === 'intake';
  const shown = intake ? 'context' : asked;
  const [tracks, setTracks] = useState<Track[] | null>(null);
  const [next, setNext] = useState<Record<number, string>>({});
  const [settings, setSettings] = useState<Settings | null>(null);
  const [transcript, setTranscript] = useState<Segment[]>([]);
  const [thinkingBy, setThinking] = useState<Record<string, boolean>>({});
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<'diagram' | 'diff' | 'transcript'>('diagram');

  useEffect(() => {
    const ws = connect((m) => {
      if (m.type === 'settings') setSettings(m.settings);
      if (m.type === 'hello') {
        setSettings(m.settings);
        setTranscript(m.transcript);
        setTracks(m.tracks?.tracks ?? []);
        setNext(m.tracks?.next ?? {});
      } else if (m.type === 'tracks') (setTracks(m.tracks), setNext(m.next));
      else if (m.type === 'segment') setTranscript((t) => [...t.slice(-299), m.segment]);
      else if (m.type === 'transcript') setTranscript(m.transcript);
      else if (m.type === 'thinking') setThinking((t) => ({ ...t, [String(m.feature ?? '')]: m.on }));
    }, () => {});
    return () => ws.close();
  }, []);

  const track = tracks && (tracks.find((t) => t.number === wanted) ?? [...tracks].reverse().find((t) => t.status === 'open') ?? tracks.at(-1));
  // The track's feature is this room: calls and voice go to it, and only its conversation shows.
  const feature = track?.feature;
  useEffect(() => {
    setRoomFeature(feature);
    return () => setRoomFeature(null);
  }, [feature]);
  const thinking = !!thinkingBy[String(feature ?? '')];
  const said = feature == null ? transcript : transcript.filter((t) => t.feature === feature);
  const act = (a: Record<string, unknown>) =>
    track
      ? api
          .track(track.number, a)
          .then(() => setError(null))
          .catch((e) => setError(e.message))
      : Promise.resolve();
  // Ask the room's agent, the moderator: it acts with the track tools, as when someone says it.
  const ask = (text: string) => api.say(text, 'Room').catch((e) => setError(e.message));

  if (!tracks) return <div className="rm-empty">Connecting…</div>;
  if (!track)
    return (
      <Empty
        onSeed={() =>
          seedExample((n, a) => api.track(n, a))
            .then((n) => (location.hash = `/room/${n}`))
            .catch((e) => setError(e.message))
        }
        error={error}
      />
    );

  const level = shown ?? track.stage;
  const stage = track.stages.find((s) => s.level === level)!;
  const gate = (g: GateKind) => stage.gates.find((x) => x.kind === g)?.state ?? 'open';
  const records = track.records.filter((r) => r.level === level);
  const open = records.filter((r) => r.status === 'proposed');
  const taking = track.participants.filter((p) => p.answers?.[level]?.stance === 'in');
  const unasked = track.participants.filter((p) => !p.answers?.[level]);
  const go = (l: TrackLevel) => (location.hash = `/room/${track.number}/${l}`);
  const here = level === track.stage;
  const lastReply = [...said].reverse().find((t) => t.source === 'agent:moderator');

  // The moderator's recommendation and the buttons that carry it out.
  const active = (['stakeholders', 'proposals', 'decisions', 'spec'] as GateKind[]).find((g) => gate(g) === 'active');
  const actions: { label: string; run: () => void; primary?: boolean }[] = [];
  if (!here) actions.push({ label: `Review the ${level} stage`, run: () => act({ do: 'review', level }), primary: true });
  else if (active === 'stakeholders' && unasked.some((p) => p.kind === 'agent'))
    actions.push({ label: 'Ask the agent proxies', primary: true, run: () => act({ do: 'consult', gate: 'stakeholders', level }) });
  else if (active === 'proposals' && records.length === 0)
    actions.push({ label: 'Ask the proxies for proposals', primary: true, run: () => act({ do: 'consult', gate: 'proposals', level }) });
  else if (active === 'spec' && !stage.spec) actions.push({ label: 'Write the spec', primary: true, run: () => ask(`Moderator, write the spec of the ${level} stage from its decisions.`) });
  else if (active && !(active === 'decisions' && open.length))
    actions.push({ label: `Pass: ${GATE_LABEL[active].toLowerCase()}`, primary: true, run: () => act({ do: 'pass', gate: active, level }) });
  if (here && !active && stage.gates.every((g) => g.state === 'passed') && track.status === 'open')
    actions.push({ label: level === 'code' ? 'Finish the track' : 'Go to the next stage', primary: true, run: () => act({ do: 'advance' }).then(() => (location.hash = `/room/${track.number}`)) });
  if (here && active === 'decisions' && open.length) actions.push({ label: "Ask the proxies' views", run: () => act({ do: 'consult', gate: 'decisions', level }) });
  if (here && active === 'decisions' && open.length && level !== 'code') actions.push({ label: 'Too uncertain: let agents continue', run: () => act({ do: 'delegate', level }) });

  return (
    <div className="rm">
      <header className="rm-top">
        <a className="rm-back" href="#/" title="Back to Home">
          <img src="/favicon.svg" alt="" width={20} height={20} />
          speculOS
        </a>
        <span
          className="rm-track"
          title={[track.intake.epic, ...(track.intake.stories ?? [])]
            .filter((t) => !!t)
            .map((t) => `${t!.key} ${t!.title}\n${t!.body ?? ''}`)
            .join('\n\n')}
        >
          {track.intake.epic && <span className="rm-key">{track.intake.epic.key}</span>} {track.title}
        </span>
        <ol className="rm-stages">
          <li>
            <button className={intake ? 'here' : ''} onClick={() => (location.hash = `/room/${track.number}/intake`)} aria-current={intake ? 'step' : undefined}>
              Intake
            </button>
          </li>
          {LEVELS.map((l) => {
            const s = track.stages.find((x) => x.level === l)!;
            const done = s.gates.every((g) => g.state === 'passed');
            return (
              <li key={l}>
                <button className={`${l === level && !intake ? 'here' : ''}${done ? ' done' : ''}`} onClick={() => go(l)} aria-current={l === level && !intake ? 'step' : undefined}>
                  {done ? '✓ ' : ''}
                  {cap(l)}
                  {l === track.stage && l !== level && <span className="rm-agents">room</span>}
                  {s.delegated && <span className="rm-agents">agents</span>}
                </button>
              </li>
            );
          })}
        </ol>
      </header>

      <main className="rm-stage">
        <div className="rm-tabs" role="tablist">
          <button role="tab" aria-selected={tab === 'diagram'} onClick={() => setTab('diagram')}>
            Diagram
          </button>
          <button role="tab" aria-selected={tab === 'diff'} onClick={() => setTab('diff')}>
            Diff
          </button>
          <button role="tab" aria-selected={tab === 'transcript'} onClick={() => setTab('transcript')}>
            Transcript
          </button>
        </div>
        {intake || tab === 'diff' ? (
          <StageDiff key={`${track.number}:${intake ? 'intake' : level}`} input={trackDiff(track, intake ? 'intake' : level)} />
        ) : tab === 'diagram' ? (
          <Diagram key={`${track.number}:${level}`} track={track} level={level} />
        ) : (
          <div className="rm-transcript-tab">
            <RoomChat transcript={said} name="Room" />
          </div>
        )}
      </main>

      <aside className="rm-side">
        <section className="rm-moderator">
          <div className="rm-mod-head">
            <ModFace style={settings?.moderator?.style ?? 'wim'} small />
            <b>Moderator</b>
            {thinking && <span className="rm-muted">thinking…</span>}
          </div>
          <p className="rm-mod-next">{here ? next[track.number] || 'Nothing to do here.' : `You are looking back at the ${level} stage; the room is at the ${track.stage} stage.`}</p>
          {lastReply && lastReply.text !== next[track.number] && <p className="rm-mod-said">{lastReply.text}</p>}
          {actions.length > 0 && (
            <div className="rm-mod-acts">
              {actions.map((a) => (
                <button key={a.label} className={`rm-btn${a.primary ? ' primary' : ''}`} onClick={a.run}>
                  {a.label}
                </button>
              ))}
            </div>
          )}
          {error && <p className="rm-error">{error}</p>}
          <p className="rm-hint">Or say it: “accept DR-4”, “make DR-3 an ADR”, “next stage”.</p>
        </section>

        <section>
          <h3>Gates</h3>
          <ol className="rm-gates">
            {stage.gates.map(({ kind, state }) => (
              <li key={kind} className={state}>
                <span className="rm-dot" aria-hidden="true" />
                <div className="rm-gate-body">
                  <b>{GATE_LABEL[kind]}</b>
                  {kind === 'stakeholders' && (
                    <p>{state === 'open' ? 'Each stakeholder says whether it takes part.' : `${taking.length} take part${unasked.length ? ` · ${unasked.length} not asked yet` : ''}`}</p>
                  )}
                  {kind === 'proposals' && <p>{records.length ? `${records.length} proposed` : 'Who takes part lists the decisions this stage needs.'}</p>}
                  {kind === 'decisions' && (
                    <>
                      {records.length > 0 && <p>{records.length - open.length} of {records.length} made</p>}
                      {records.map((r) => (
                        <RecordRow key={r.number} r={r} act={act} />
                      ))}
                      {(stage.uncertain?.length ?? 0) > 0 && state !== 'passed' && (
                        <ul className="rm-uncertain">
                          {stage.uncertain!.map((u) => (
                            <li key={u}>{u}</li>
                          ))}
                        </ul>
                      )}
                    </>
                  )}
                  {kind === 'spec' && <p>{stage.spec ?? 'The spec of this stage, the input of the next one.'}</p>}
                </div>
              </li>
            ))}
          </ol>
        </section>

        <section>
          <h3>Architecture decisions</h3>
          {!track.records.some((r) => r.adr) && <p className="rm-muted">None from this track yet.</p>}
          {track.records
            .filter((r) => r.adr)
            .map((r) => (
              <div key={r.number} className="rm-dr adr">
                <span className="rm-key">ADR {String(r.adr).padStart(4, '0')}</span> {r.title}
                <div className="rm-dr-meta">
                  DR-{r.number}, {r.level} stage
                </div>
              </div>
            ))}
        </section>
      </aside>

      <Table track={track} level={level} settings={settings} />
    </div>
  );
}

function RecordRow({ r, act }: { r: StageRecord; act: (a: Record<string, unknown>) => unknown }) {
  return (
    <div className={`rm-dr ${r.status}`}>
      <div>
        <span className="rm-key">DR-{r.number}</span> {r.title}
      </div>
      <div className="rm-dr-meta">
        {r.by} · {r.status === 'delegated' ? 'handed to agents' : r.status}
        {r.adr && <span className="rm-adr">ADR {String(r.adr).padStart(4, '0')}</span>}
      </div>
      <div className="rm-dr-acts">
        {r.status !== 'accepted' && <button onClick={() => act({ do: 'decide', record: r.number, status: 'accepted' })}>Accept</button>}
        {r.status === 'proposed' && <button onClick={() => act({ do: 'decide', record: r.number, status: 'rejected' })}>Reject</button>}
        {r.status === 'accepted' && !r.adr && <button onClick={() => act({ do: 'promote', record: r.number })}>Make it an ADR</button>}
      </div>
    </div>
  );
}

/** The stage's part of its view, as boxes or as a sequence, with the artifacts on its nodes. */
function Diagram({ track, level }: { track: Track; level: TrackLevel }) {
  const stage = track.stages.find((s) => s.level === level)!;
  const [mode, setMode] = useState<'boxes' | 'sequence'>('boxes');
  const [selected, setSelected] = useState<string | null>(null);
  const [view, setView] = useState<View | null>(null);
  const [layout, setLayout] = useState<Layout | null>(null);
  const nodes = stage.nodes ?? [];
  const nodeKey = nodes.join(',');
  useEffect(() => {
    if (!stage.view) return;
    let cancelled = false;
    const keep = new Set(nodeKey ? nodeKey.split(',') : []);
    api.view(stage.view, 'all').then(async (v) => {
      const ns = keep.size ? v.nodes.filter((n) => keep.has(n.id) || v.nodes.some((c) => keep.has(c.id) && c.boundary === n.id)) : v.nodes;
      const ids = new Set(ns.map((n) => n.id));
      const part = { ...v, key: `room:${level}`, nodes: ns, edges: v.edges.filter((e) => ids.has(e.from) && ids.has(e.to)), diff: undefined };
      await document.fonts.ready;
      const l = await layoutView(part);
      if (!cancelled) (setView(part), setLayout(l));
    });
    return () => {
      cancelled = true;
    };
  }, [stage.view, nodeKey, level]);

  if (!stage.view) return <div className="rm-empty">No view chosen for this stage yet. Say which part of the model matters here.</div>;
  const byNode = new Map<string, TrackArtifact[]>();
  for (const a of track.artifacts) if (!nodes.length || nodes.includes(a.node)) byNode.set(a.node, [...(byNode.get(a.node) ?? []), a]);
  const name = (id: string) => view?.nodes.find((n) => n.id === id)?.name ?? id;
  return (
    <>
      <div className="rm-stage-head">
        <div className="rm-modes" role="group" aria-label="Diagram">
          <button aria-pressed={mode === 'boxes'} onClick={() => setMode('boxes')}>
            Boxes
          </button>
          <button aria-pressed={mode === 'sequence'} onClick={() => setMode('sequence')} disabled={!stage.steps?.length}>
            Sequence
          </button>
        </div>
        {byNode.size > 0 && (
          <div className="rm-art-chips">
            Artifacts:
            {[...byNode].map(([node, list]) => (
              <button key={node} className={selected === node ? 'on' : ''} onClick={() => setSelected(selected === node ? null : node)}>
                {name(node)} <span>{list.length}</span>
              </button>
            ))}
          </div>
        )}
      </div>
      {mode === 'boxes' || !view ? (
        <Canvas layout={layout} layoutKey={view?.key} viewKey={`room:${level}`} paint={paint} selected={selected} flowStep={0} onSelect={setSelected} onZoom={() => {}} />
      ) : (
        <div className="rm-seq">
          <Sequence
            steps={(stage.steps ?? []).map((s, i) => ({ index: i + 1, from: s.from, to: s.to, label: s.label }))}
            nodes={view.nodes}
            model={{ elements: [] } as unknown as Model}
            paint={paint}
            step={0}
            selected={selected}
            onStep={() => {}}
            onSelect={setSelected}
          />
        </div>
      )}
      {selected && (
        <aside className="rm-drawer">
          <div className="rm-drawer-head">
            <b>{name(selected)}</b>
            <button onClick={() => setSelected(null)} aria-label="Close">
              ×
            </button>
          </div>
          {!byNode.get(selected)?.length && <p className="rm-muted">No artifacts for this node yet.</p>}
          {[...(byNode.get(selected) ?? [])].reverse().map((a) => (
            <div key={a.number} className="rm-art">
              <div className="rm-art-head">
                <span className="rm-kind">{a.kind.replace('-', ' ')}</span>
                <b>{a.title}</b>
              </div>
              <ArtifactDiff a={a} feature={track.feature} />
              <div className="rm-dr-meta">
                {a.by} · {a.date}
                {a.unblocks && ` · for DR-${a.unblocks}`}
              </div>
            </div>
          ))}
        </aside>
      )}
    </>
  );
}

/** The participants around a round table, and the room microphone. */
function Table({ track, level, settings }: { track: Track; level: TrackLevel; settings: Settings | null }) {
  const [voice, setVoice] = useState('idle');
  const [meter, setMeter] = useState(0);
  const mic = useRef<VoiceSession | null>(null);
  useEffect(() => () => mic.current?.stop(), []);
  const join = async () => {
    if (mic.current) {
      mic.current.stop();
      mic.current = null;
      setVoice('idle');
      setMeter(0);
      return;
    }
    if (!settings) return;
    try {
      mic.current = await startVoice(settings.voiceUrl, 'Room', 'room', {
        onLevel: setMeter,
        onStatus: (st, d) => setVoice(d ? `${st}: ${d}` : st),
        onMessage: (m) => m.type === 'error' && setVoice(`error: ${m.error}`),
      });
    } catch (e) {
      setVoice(`error: ${e instanceof Error ? e.message : e}`);
    }
  };
  const seats = seating(track.participants);
  const [pick, setPick] = useState<string | null>(null);
  const [error, setError] = useState('');
  const [people, setPeople] = useState<{ id: string; name: string; role: string }[]>([]);
  const [agents, setAgents] = useState<{ id: string; name: string; role: string }[]>([]);
  useEffect(() => {
    fetch('/api/people').then((r) => r.json()).then(setPeople).catch(() => {});
    api.agents().then((as) => setAgents(as.map((a) => a.agent).filter((a) => a.enabled && a.id !== 'moderator' && !a.id.startsWith('cat')))) .catch(() => {});
  }, []);
  const act = (a: Record<string, unknown>) => api.track(track.number, a);
  const picked = track.participants.find((p) => p.id === pick);
  // Who can take a seat: people and agents not at the table yet.
  const free = [
    ...people.filter((p) => !track.participants.some((q) => q.id === p.id)).map((p) => ({ ...p, kind: 'person' })),
    ...agents.filter((a) => !track.participants.some((q) => q.id === a.id)).map((a) => ({ ...a, kind: 'agent' })),
  ];
  // Swap: the newcomer takes the seat's role, the old holder leaves.
  const seat = async (id: string, out?: string) => {
    const who = free.find((f) => f.id === id) ?? (id.startsWith('cat-') ? { id, name: `${picked?.name}'s cat`, kind: 'agent', role: '' } : null);
    const back = out?.startsWith('cat-') ? people.find((p) => `cat-${p.id}` === out) : undefined;
    const n = who ?? (back ? { ...back, kind: 'person' } : null);
    if (!n) return;
    try {
      await act({ do: 'join', id: n.id, name: n.name, kind: n.kind, role: picked?.role || n.role });
      if (out) await act({ do: 'leave', id: out });
      setPick(null);
      setError('');
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };
  const personOf = (id: string) => people.find((p) => `cat-${p.id}` === id);
  return (
    <footer className="rm-people">
      <div className="rm-table">
        <div className="rm-tabletop" aria-hidden="true" />
        {seats.map((p, i) => {
          const a = p.answers?.[level];
          const s = a?.stance ?? 'unasked';
          // Seats on the upper half of an ellipse around the table, left to right.
          const angle = Math.PI - ((i + 0.5) * Math.PI) / seats.length;
          return (
            <div
              key={p.id}
              className={`rm-person ${p.kind} ${s}${pick === p.id ? ' picked' : ''}`}
              role="button"
              tabIndex={0}
              onClick={() => setPick(pick === p.id ? null : p.id)}
              style={{ left: `${50 + 40 * Math.cos(angle)}%`, bottom: `${8 + 100 * Math.sin(angle)}px` }}
              title={`${p.name}, ${p.role}. ${a ? a.why : 'Not asked yet'}`}
            >
              {p.id === 'moderator' ? <ModFace style={settings?.moderator?.style ?? 'wim'} small /> : p.id.startsWith('cat-') ? (
                <span className="rm-avatar rm-cat" title={`${p.name}: an agent that answers from their rules`}>
                  {p.name[0]}
                  <i aria-hidden="true">🐈</i>
                </span>
              ) : (
                <span className="rm-avatar">{p.kind === 'agent' ? '◆' : p.name[0]}</span>
              )}
              <span className="rm-pname">{p.name}</span>
              <span className="rm-pstate">{s === 'in' ? 'takes part' : s === 'out' ? 'not needed' : '…'}</span>
            </div>
          );
        })}
      </div>
      <div className="rm-controls">
        <div className="rm-seatpanel">
          {picked ? (
            <>
              <b>{picked.name}</b>
              {picked.role && <span className="rm-muted"> · {picked.role}</span>}
              {picked.id !== 'moderator' && (
                <>
                  <select value="" onChange={(e) => seat(e.target.value, picked.id)} aria-label={`Swap ${picked.name} for`}>
                    <option value="">Swap for…</option>
                    {free.map((f) => (
                      <option key={f.id} value={f.id}>
                        {f.name}
                        {f.kind === 'agent' ? ' (agent)' : ''}
                      </option>
                    ))}
                  </select>
                  <div className="rm-seatacts">
                    {picked.kind === 'person' && people.some((p) => p.id === picked.id) && (
                      <button className="rm-btn" onClick={() => seat(`cat-${picked.id}`, picked.id)} title="An agent that speaks from their rules in speculos/people">
                        Send their cat
                      </button>
                    )}
                    {personOf(picked.id) && (
                      <button className="rm-btn" onClick={() => seat(personOf(picked.id)!.id, picked.id)}>
                        Bring {personOf(picked.id)!.name} back
                      </button>
                    )}
                    <button className="rm-btn" onClick={() => act({ do: 'leave', id: picked.id }).then(() => setPick(null), (e) => setError(e.message))}>
                      Leave the table
                    </button>
                  </div>
                </>
              )}
            </>
          ) : (
            <select value="" onChange={(e) => seat(e.target.value)} aria-label="Seat someone">
              <option value="">Seat someone…</option>
              {free.map((f) => (
                <option key={f.id} value={f.id}>
                  {f.name}
                  {f.kind === 'agent' ? ' (agent)' : ''}
                </option>
              ))}
            </select>
          )}
          {error && <p className="rm-error">{error}</p>}
        </div>
        <button className={`rm-btn rm-join${mic.current ? ' live' : ''}`} onClick={join} disabled={!settings} title={voice === 'idle' ? 'Listen with this microphone (ElevenLabs Scribe)' : voice}>
          <span className="rm-meter" style={{ transform: `scaleY(${Math.min(1, meter * 8)})` }} />
          {mic.current ? (voice === 'live' ? 'Listening' : voice) : 'Join with the room microphone'}
        </button>
      </div>
    </footer>
  );
}

function Empty({ onSeed, error }: { onSeed: () => void; error: string | null }) {
  return (
    <div className="rm-empty">
      <p>No track yet. Start one by voice in the room (“start a track for SPEC-12…”), or load the example.</p>
      <button className="rm-btn primary" onClick={onSeed}>
        Start the example track
      </button>
      {error && <p className="rm-error">{error}</p>}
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
