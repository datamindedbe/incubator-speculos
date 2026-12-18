/**
 * The floors: every open feature is an elevator that rides from Idea down to
 * Code. The Building shows them all; the room shows the floor the room is
 * on, with its crew around a table, the facilitator's agenda and the gate.
 */
import { useEffect, useMemo, useState } from 'react';
import { api, report } from './api';
import { LEVELS, type AgentInfo, type Decision, type Feature, type FloorInfo, type Level, type ModeratorStyle, type Segment, type Settings } from './types';
import './floors.css';

export const FLOOR: Record<Level, { title: string; color: string; expert: string }> = {
  idea: { title: 'Idea', color: '#f59e0b', expert: 'Product' },
  domain: { title: 'Domain', color: '#ec4899', expert: 'Domain expert' },
  context: { title: 'Context', color: '#8b5cf6', expert: 'Architect' },
  container: { title: 'Container', color: '#3b82f6', expert: 'Architect' },
  component: { title: 'Component', color: '#06b6d4', expert: 'Specifier' },
  code: { title: 'Code', color: '#10b981', expert: 'Implementer' },
};

/** The level a view key is on, as the server sees it. */
export function levelOfView(view: string): Level | null {
  const k = view.split(':')[0];
  if (k === 'idea') return 'idea';
  if (k === 'contextmap' || k === 'domain') return 'domain';
  if (k === 'landscape' || k === 'context') return 'context';
  if (k === 'containers') return 'container';
  if (k === 'components') return 'component';
  if (k === 'code') return 'code';
  return null;
}

const floorOf = (f: Feature, l: Level): FloorInfo | undefined => f.floors?.find((x) => x.level === l);
const issueUrl = (i?: string) => (i && /^https?:/.test(i) ? i : undefined);
const issueLabel = (i: string) => i.match(/\/issues\/(\d+)/)?.[1]?.replace(/^/, '#') ?? i;
const initials = (n: string) =>
  n
    .replace(/^proxy:/, '')
    .split(/[\s.-]+/)
    .map((p) => p[0])
    .join('')
    .slice(0, 2)
    .toUpperCase();
const HUES = ['c1', 'c2', 'c3', 'c4', 'c5'];
const hueOf = (n: string) => HUES[[...n].reduce((a, c) => a + c.charCodeAt(0), 0) % HUES.length];

type Who = { kind: 'person' | 'proxy' | 'agent' | 'empty'; id: string; name: string };

/** Who fills a role, as people see it. */
function whoIs(value: string | undefined, agents: AgentInfo[]): Who {
  if (!value) return { kind: 'empty', id: '', name: 'nobody' };
  if (value.startsWith('proxy:')) return { kind: 'proxy', id: value, name: value.slice(6) };
  const a = agents.find((x) => x.agent.id === value);
  if (a) return { kind: 'agent', id: value, name: a.agent.name };
  if (/^[a-z][a-z-]*$/.test(value)) return { kind: 'agent', id: value, name: value.replace(/-/g, ' ') };
  return { kind: 'person', id: value, name: value };
}

export function Avatar({ who, small, speaking, away, role }: { who: Who; small?: boolean; speaking?: boolean; away?: boolean; role?: string }) {
  const cls = `${small ? ' sm' : ''}${speaking ? ' speaking' : ''}`;
  if (who.kind === 'empty') return <div className={`fl-av fl-empty${cls}`} title={`${role ?? 'Role'}: nobody yet`}>?</div>;
  if (who.kind === 'agent')
    return (
      <div className={`fl-ag${role === 'Facilitator' ? ' fac' : ''}${cls}`} title={`${who.name}${role ? ` · ${role}` : ''} (agent)`}>
        {role === 'Facilitator' ? '◎' : '✦'}
      </div>
    );
  return (
    <div className={`fl-av ${hueOf(who.name)}${who.kind === 'proxy' || away ? ' away' : ''}${cls}`} title={`${who.name}${who.kind === 'proxy' ? "'s proxy agent" : ''}${role ? ` · ${role}` : ''}`}>
      {initials(who.name)}
      {who.kind === 'proxy' && <span className="fl-sat">✦</span>}
    </div>
  );
}

// ---------------------------------------------------------------------------
// The building
// ---------------------------------------------------------------------------

export function Building({ features, agents, decisions, current, onEnter }: { features: Feature[]; agents: AgentInfo[]; decisions: Decision[]; current: number | null; onEnter: (f: Feature) => void }) {
  const open = features.filter((f) => f.status === 'open').sort((a, b) => a.number - b.number);
  const done = features.filter((f) => f.status === 'done');
  const [crewOf, setCrewOf] = useState<Feature | null>(null);
  const [adding, setAdding] = useState(false);
  return (
    <div className="fl-building">
      <div className="fl-bhead">
        <h2>The building</h2>
        <span>Every open feature is an elevator. Open its doors to work on it.</span>
        <span className="fl-sp" />
        <button className="btn" onClick={() => setAdding(true)}>
          ＋ New feature
        </button>
      </div>
      {adding && <NewFeature onClose={() => setAdding(false)} />}
      {open.length === 0 ? (
        <div className="fl-emptyb">No features in the building yet. Start one from an idea or a GitHub issue.</div>
      ) : (
        <div className="fl-tower" style={{ gridTemplateColumns: `170px repeat(${open.length}, minmax(170px, 1fr))`, gridTemplateRows: `auto repeat(${LEVELS.length}, 74px)` }}>
          <div style={{ gridRow: 1, gridColumn: 1 }} />
          {open.map((f, i) => (
            <div key={`r${f.number}`} className={`fl-roof${f.number === current ? ' here' : ''}`} style={{ gridRow: 1, gridColumn: i + 2 }}>
              <span className="n">
                {String(f.number).padStart(4, '0')}
                <button className="fl-crewb" onClick={() => setCrewOf(f)} title="Who fills the roles on each floor">
                  👥 crew
                </button>
              </span>
              <b>{f.title}</b>
              <div className="badges">
                {f.issue && (issueUrl(f.issue) ? <a className="fl-tag" href={issueUrl(f.issue)} target="_blank" rel="noreferrer">{issueLabel(f.issue)}</a> : <span className="fl-tag">{f.issue}</span>)}
                {f.pr && <a className="fl-tag" href={f.pr} target="_blank" rel="noreferrer">draft PR</a>}
                {f.number === current && <span className="fl-tag here">room is here</span>}
              </div>
            </div>
          ))}
          {open.map((f, i) => (
            <div key={`s${f.number}`} className="fl-shaft" style={{ gridRow: `2 / ${LEVELS.length + 2}`, gridColumn: i + 2 }} />
          ))}
          {LEVELS.map((l, r) => (
            <div key={l} className="fl-flabel" style={{ gridRow: r + 2, gridColumn: 1 }}>
              <i style={{ background: FLOOR[l].color }} />
              <div>
                {FLOOR[l].title}
                <small>{open[0] ? floorOf(open[0], l)?.spec : ''}</small>
              </div>
            </div>
          ))}
          {LEVELS.map((l, r) => (
            <div key={`line${l}`} className="fl-fline" style={{ gridRow: r + 2, gridColumn: `2 / ${open.length + 2}` }} />
          ))}
          {open.map((f, i) =>
            LEVELS.map((l, r) => {
              const at = LEVELS.indexOf(f.level);
              const fl = floorOf(f, l);
              const crew = fl ? fl.roles.map((role) => whoIs(fl.crew[role], agents)) : [];
              const auto = crew.length > 0 && crew.every((w) => w.kind === 'agent');
              const missing = crew.filter((w) => w.kind === 'empty').length;
              const adrs = decisions.filter((d) => d.feature === f.number && d.level === l).length;
              const filled = fl?.sections.reduce((n, [, items]) => n + items.length, 0) ?? 0;
              if (r === at) {
                return (
                  <button key={`c${f.number}${l}`} className="fl-car" style={{ gridRow: r + 2, gridColumn: i + 2, ['--fc' as string]: FLOOR[l].color }} onClick={() => onEnter(f)} title="Open the doors">
                    {fl?.gate.some((g) => !g.ok) && <span className="fl-light" title={fl.gate.filter((g) => !g.ok).map((g) => g.what).join('\n')} />}
                    <span className="ppl">
                      {fl?.roles.map((role) => <Avatar key={role} who={whoIs(fl.crew[role], agents)} role={role} small />)}
                    </span>
                    <span className="go">⇄</span>
                  </button>
                );
              }
              return (
                <div key={`m${f.number}${l}`} className="fl-cell" style={{ gridRow: r + 2, gridColumn: i + 2 }}>
                  {r < at && <i className="fl-dot" style={{ background: FLOOR[l].color }} title={`${FLOOR[l].title}: ${filled} items in the spec`} />}
                  <span className="fl-marks">
                    {adrs > 0 && <span title={`${adrs} decision${adrs > 1 ? 's' : ''} on this floor`}>◆{adrs}</span>}
                    {auto && <span title="Every role is an agent: this floor runs on its own">⚡</span>}
                    {missing > 0 && r > at && r === at + 1 && <span className="bad" title="A must-have role on the next floor is empty">⚠</span>}
                  </span>
                </div>
              );
            }),
          )}
        </div>
      )}
      <div className="fl-archive">
        <h3>Archive · every merged feature is a version</h3>
        <div className="row">
          {done.length ? done.map((f) => <div key={f.number} className="vchip"><span className="vv">{String(f.number).padStart(4, '0')}</span>{f.title}</div>) : <span className="muted">Nothing merged yet.</span>}
        </div>
      </div>
      <div className="fl-legend">
        <span><Avatar who={{ kind: 'person', id: 'x', name: 'Jonny' }} small /> person</span>
        <span><Avatar who={{ kind: 'proxy', id: 'x', name: 'Jan' }} small /> a person's proxy agent</span>
        <span><Avatar who={{ kind: 'agent', id: 'x', name: 'agent' }} small /> agent</span>
        <span><Avatar who={{ kind: 'empty', id: '', name: '' }} small /> role not filled</span>
        <span>◆ decisions (ADRs) on a floor</span>
        <span>⚡ all roles are agents</span>
        <span><i className="fl-light static" /> the gate is not green</span>
      </div>
      {crewOf && <CrewDialog feature={features.find((x) => x.number === crewOf.number) ?? crewOf} agents={agents} onClose={() => setCrewOf(null)} />}
    </div>
  );
}

function NewFeature({ onClose }: { onClose: () => void }) {
  const [title, setTitle] = useState('');
  const [why, setWhy] = useState('');
  const [issue, setIssue] = useState('');
  return (
    <form
      className="fl-new"
      onSubmit={(e) => {
        e.preventDefault();
        if (!title.trim() || !why.trim()) return;
        api.act({ do: 'feature', title, why, issue: issue || undefined }).then(onClose, report);
      }}
    >
      <input autoFocus placeholder="Title, e.g. Add a HubSpot link button per client" value={title} onChange={(e) => setTitle(e.target.value)} />
      <input placeholder="Why: the problem, and who has it" value={why} onChange={(e) => setWhy(e.target.value)} />
      <input placeholder="GitHub issue (URL or #46), optional" value={issue} onChange={(e) => setIssue(e.target.value)} />
      <button className="btn primary" disabled={!title.trim() || !why.trim()}>Start on the Idea floor</button>
      <button type="button" className="btn" onClick={onClose}>Cancel</button>
    </form>
  );
}

/** Who fills which role on every floor of a feature. */
export function CrewDialog({ feature, agents, onClose }: { feature: Feature; agents: AgentInfo[]; onClose: () => void }) {
  const people = useMemo(() => {
    const names = new Set<string>(JSON.parse(localStorage.getItem('speculos.people') ?? '[]'));
    const me = localStorage.getItem('speculos.name');
    if (me) names.add(me);
    for (const fl of feature.floors ?? []) for (const v of Object.values(fl.crew)) if (whoIs(v, agents).kind === 'person') names.add(v);
    return [...names].sort();
  }, [feature, agents]);
  const [newPerson, setNewPerson] = useState('');
  const set = (level: Level, role: string, who: string) => api.act({ do: 'crew', feature: feature.number, level, role, who }).catch(report);
  const me = localStorage.getItem('speculos.name') ?? '';
  return (
    <div className="fl-modal" onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div className="fl-mbox">
        <div className="fl-mhead">
          <h3>Crew · {String(feature.number).padStart(4, '0')} {feature.title}</h3>
          <span className="fl-sp" />
          {me && (
            <button className="btn" onClick={() => LEVELS.forEach((l) => set(l, 'Owner', me))}>
              {me} owns every floor
            </button>
          )}
          <button className="btn ghost" onClick={onClose} aria-label="Close">✕</button>
        </div>
        <p className="muted">Every floor has must-have roles. Fill each with a person, their proxy, or an agent. A floor where every role is an agent runs on its own (⚡) and comes back to the owner for review.</p>
        <div className="fl-crew">
          {(feature.floors ?? []).map((fl) => {
            const crew = fl.roles.map((r) => whoIs(fl.crew[r], agents));
            return (
              <div key={fl.level} className="fl-crow">
                <div className="fl-cfl">
                  <i style={{ background: FLOOR[fl.level].color }} />
                  {FLOOR[fl.level].title}
                  {crew.every((w) => w.kind === 'agent') && <span className="fl-tag">⚡ automatic</span>}
                  {crew.some((w) => w.kind === 'empty') && <span className="fl-tag bad">{crew.filter((w) => w.kind === 'empty').length} missing</span>}
                  {feature.level === fl.level && <span className="fl-tag here">here now</span>}
                </div>
                <div className="fl-croles">
                  {fl.roles.map((role) => (
                    <label key={role}>
                      {role}
                      <select value={fl.crew[role] ?? ''} onChange={(e) => set(fl.level, role, e.target.value)}>
                        <option value="">— nobody —</option>
                        <optgroup label="Agents">
                          {agents.map((a) => (
                            <option key={a.agent.id} value={a.agent.id}>✦ {a.agent.name}</option>
                          ))}
                          {fl.crew[role] && whoIs(fl.crew[role], agents).kind === 'agent' && !agents.some((a) => a.agent.id === fl.crew[role]) && <option value={fl.crew[role]}>✦ {fl.crew[role]} (not set up yet)</option>}
                        </optgroup>
                        <optgroup label="People">
                          {people.map((p) => <option key={p} value={p}>{p}</option>)}
                        </optgroup>
                        <optgroup label="Proxies">
                          {people.map((p) => <option key={p} value={`proxy:${p}`}>{p}'s proxy</option>)}
                        </optgroup>
                      </select>
                    </label>
                  ))}
                </div>
              </div>
            );
          })}
        </div>
        <form
          className="fl-addp"
          onSubmit={(e) => {
            e.preventDefault();
            const n = newPerson.trim();
            if (!n) return;
            const list = new Set<string>(JSON.parse(localStorage.getItem('speculos.people') ?? '[]'));
            list.add(n);
            localStorage.setItem('speculos.people', JSON.stringify([...list]));
            setNewPerson('');
          }}
        >
          <input placeholder="Add a person you can pull in" value={newPerson} onChange={(e) => setNewPerson(e.target.value)} />
          <button className="btn">Add</button>
        </form>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// The ride
// ---------------------------------------------------------------------------

export function RideOverlay({ to, title, onDone }: { to: Level; title: string; onDone: () => void }) {
  const [shut, setShut] = useState(false);
  useEffect(() => {
    const a = requestAnimationFrame(() => setShut(true));
    const b = window.setTimeout(() => setShut(false), 1100);
    const c = window.setTimeout(onDone, 1600);
    return () => (cancelAnimationFrame(a), clearTimeout(b), clearTimeout(c));
  }, [onDone]);
  return (
    <div className={`fl-ride${shut ? ' shut' : ''}`}>
      <div className="door l" />
      <div className="door r" />
      <div className="ind">
        <div className="num">{LEVELS.length - LEVELS.indexOf(to)}</div>
        <div className="nm">{FLOOR[to].title}</div>
        <div className="sub">{title}</div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// The room
// ---------------------------------------------------------------------------

const STEPS = ['Frame', 'Explore', 'Cluster', 'Converge', 'Check'];

/** The bar over the diagram: the floor, the agenda, the mode and the elevator buttons. */
export function RoomBar({ feature, level, mode, onMode, onBuilding }: { feature: Feature; level: Level; mode: 'explore' | 'converge'; onMode: (m: 'explore' | 'converge') => void; onBuilding: () => void }) {
  const fl = floorOf(feature, level);
  const red = fl?.gate.filter((g) => !g.ok) ?? [];
  const on = LEVELS.filter((l) => floorOf(feature, l)?.on !== false);
  const i = on.indexOf(level) >= 0 ? on.indexOf(level) : LEVELS.indexOf(level);
  const me = localStorage.getItem('speculos.name') || 'Someone';
  const step = mode === 'explore' ? 1 : red.length ? 3 : 4;
  const facil = (text: string) => api.say(text, me).catch(report);
  return (
    <div className="fl-roombar" style={{ ['--fc' as string]: FLOOR[level].color }}>
      <button className="btn ghost" onClick={onBuilding} title="Back to the building">← Building</button>
      <span className="fl-rtitle" title={feature.title}>{String(feature.number).padStart(4, '0')} · {feature.title}</span>
      <span className="fl-fpill"><i />{FLOOR[level].title} floor</span>
      <span className="fl-sp" />
      <button className="btn" disabled={i === 0} onClick={() => api.act({ do: 'up' }).catch(report)} title="Ride up to refine">▲</button>
      <button
        className={`btn${red.length ? '' : ' primary'}`}
        disabled={i === on.length - 1}
        title={red.length ? `The gate is not green:\n${red.map((g) => `· ${g.what}`).join('\n')}` : 'Leave this floor; its spec travels down'}
        onClick={() => api.act({ do: 'down' }).catch(report)}
      >
        ▼ {on[i + 1] ? FLOOR[on[i + 1]].title : ''}
      </button>
      <span className="fl-break" />
      <span className="fl-agenda">
        {STEPS.map((s, k) => (
          <span key={s} className={k === step ? 'on' : k < step ? 'done' : ''}>{k < step ? '✓ ' : ''}{s}</span>
        ))}
      </span>
      <span className="fl-sp" />
      <span className="fl-mode">
        <button className={mode === 'explore' ? 'on ex' : ''} onClick={() => (onMode('explore'), facil("Let's explore: ideas first, no judging yet."))}>Explore</button>
        <button className={mode === 'converge' ? 'on cv' : ''} onClick={() => (onMode('converge'), facil("Let's converge: what do we decide, and why?"))}>Converge</button>
      </span>
      <span className="fl-ftools" title="Ask the facilitator">
        <span className="fl-ag fac sm">◎</span>
        <button onClick={() => facil('Facilitator, give everyone a turn: one line each on this floor.')}>🔁 Round</button>
        <button onClick={() => facil('Facilitator, summarise what we have so far on this floor.')}>📝 Summarise</button>
        <button onClick={() => facil("Facilitator, park the last idea for later; it's for another floor.")}>🅿 Park</button>
        <button onClick={() => facil('Facilitator, call a vote on the last proposal.')}>✋ Vote</button>
      </span>
    </div>
  );
}

/** The table at the bottom of the room: who fills the roles on this floor, and who spoke. */
export function RoomTable({ feature, level, agents, transcript }: { feature: Feature; level: Level; agents: AgentInfo[]; transcript: Segment[] }) {
  const fl = floorOf(feature, level);
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);
  if (!fl) return null;
  const last = transcript.filter((s) => s.source !== 'speculos' && !s.tool).at(-1);
  const recent = last && now - last.at < 8000 ? last : null;
  const spokeLately = new Set(transcript.slice(-40).map((s) => s.speaker.toLowerCase()));
  const seats = fl.roles.map((role) => ({ role, who: whoIs(fl.crew[role], agents) }));
  // People who spoke but hold no role sit at the table too.
  const guests = [...new Set(transcript.slice(-40).filter((s) => !s.source.startsWith('agent:') && s.source !== 'speculos' && !/^(Speaker |Unknown)/.test(s.speaker)).map((s) => s.speaker))].filter(
    (n) => !seats.some((s) => s.who.name.toLowerCase() === n.toLowerCase()),
  );
  const all = [...seats, ...guests.map((g) => ({ role: 'guest', who: { kind: 'person' as const, id: g, name: g } }))];
  const speakingIs = (w: Who) => !!recent && (recent.speaker.toLowerCase() === w.name.toLowerCase() || recent.source === `agent:${w.id}`);
  return (
    <div className="fl-table">
      <div className="fl-tabletop" />
      <div className="fl-seats">
        {all.map(({ role, who }, k) => {
          const speaking = speakingIs(who);
          const away = who.kind === 'person' && !spokeLately.has(who.name.toLowerCase());
          return (
            <div key={`${role}${k}`} className="fl-seat">
              {speaking && recent && <div className={`fl-bubble${role === 'Facilitator' ? ' fac' : ''}`}><b>{recent.speaker}</b>{recent.text}</div>}
              <Avatar who={who} role={role} speaking={speaking} away={away} />
              <div className="nm">{who.kind === 'empty' ? <span className="bad">{role} missing</span> : <>{who.name}<small>{role === 'guest' ? 'guest' : role}</small></>}</div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

/** The Idea floor has no diagram: its board is the brief. */
export function IdeaBoard({ feature }: { feature: Feature | null }) {
  if (!feature) return <div className="fl-idea"><div className="fl-emptyb">No feature yet. Open the Building to start one.</div></div>;
  const fl = floorOf(feature, 'idea');
  return (
    <div className="fl-idea">
      <div className="fl-wt">Idea · {fl?.spec ?? 'Brief'}</div>
      <h1>{feature.title}</h1>
      <p className="why">{feature.why}</p>
      <div className="fl-cards">
        {(fl?.sections ?? []).map(([name, items]) => (
          <div key={name} className="fl-card">
            <h4>{name}</h4>
            {items.length ? items.map((i) => <div key={i}>{issueUrl(i) ? <a href={i} target="_blank" rel="noreferrer">{issueLabel(i)}</a> : i}</div>) : <div className="muted">—</div>}
          </div>
        ))}
      </div>
    </div>
  );
}

/** The right-hand panel for the floor: its spec, its gate and its crew. */
export function FloorPanel({ feature, level, agents, settings }: { feature: Feature | null; level: Level | null; agents: AgentInfo[]; settings?: Settings | null }) {
  const [crewOpen, setCrewOpen] = useState(false);
  if (!feature || !level) return <p className="muted" style={{ padding: 12 }}>Open a feature in the Building to see its floor.</p>;
  const fl = floorOf(feature, level);
  if (!fl) return null;
  const next = LEVELS[LEVELS.indexOf(level) + 1];
  return (
    <div className="fl-panel">
      <h3 style={{ ['--fc' as string]: FLOOR[level].color }}>
        <i />
        {fl.spec}
      </h3>
      <Moderator feature={feature} floor={fl} settings={settings ?? null} />
      <p className="muted">What the {FLOOR[level].title} floor hands {next ? `to the ${FLOOR[next].title} floor` : 'to the archive'}. Stored in <code>features/{feature.file.replace(/\.md$/, '')}/</code>.</p>
      {fl.sections.map(([name, items]) => (
        <SpecSection key={name} level={level} name={name} items={items} />
      ))}
      <div className="fl-sh">Gate</div>
      {fl.gate.map((g) => (
        <div key={g.what} className={`fl-gate${g.ok ? ' ok' : ''}`}>
          <span className="bx">{g.ok ? '✓' : ''}</span>
          {g.what}
        </div>
      ))}
      <div className="fl-sh">
        Crew <button className="btn small" onClick={() => setCrewOpen(true)}>Edit</button>
      </div>
      <div className="fl-crewlist">
        {fl.roles.map((r) => (
          <div key={r}>
            <Avatar who={whoIs(fl.crew[r], agents)} role={r} small />
            <span>{r}</span>
            <b>{whoIs(fl.crew[r], agents).name}</b>
          </div>
        ))}
      </div>
      {crewOpen && <CrewDialog feature={feature} agents={agents} onClose={() => setCrewOpen(false)} />}
    </div>
  );
}

const STYLES: { id: ModeratorStyle; name: string; tone: string }[] = [
  { id: 'jessy', name: 'Jessy', tone: 'Very polite: hedges and asks permission' },
  { id: 'wim', name: 'Wim', tone: 'Friendly and direct' },
  { id: 'kris', name: 'Kris', tone: 'Short and clear' },
  { id: 'adrian', name: 'Adrian', tone: 'Off the chart: blunt and funny' },
];

/** The moderator's corner: its style, its agenda for the floor, who it invited, and a send-back to confirm. */
function Moderator({ feature, floor, settings }: { feature: Feature; floor: FloorInfo; settings: Settings | null }) {
  const style = settings?.moderator?.style ?? 'wim';
  const agenda = floor.agenda ?? [];
  const invites = (feature.invites ?? []).filter((i) => !i.level || i.level === floor.level);
  const back = feature.sendBack;
  const floors = LEVELS.filter((l) => !settings?.floors?.length || settings.floors.includes(l));
  const [pick, setPick] = useState<Level | ''>('');
  const setStyle = (s: ModeratorStyle) => settings && api.settings({ ...settings, moderator: { voice: false, voiceId: '', ...settings.moderator, style: s } }).catch(report);
  return (
    <div className="fl-mod">
      <div className="fl-sh">
        Moderator
        <span className="fl-styles" role="radiogroup" aria-label="Moderator style">
          {STYLES.map((s) => (
            <button key={s.id} role="radio" aria-checked={style === s.id} className={style === s.id ? 'on' : ''} title={s.tone} disabled={!settings} onClick={() => setStyle(s.id)}>
              {s.name}
            </button>
          ))}
        </span>
      </div>
      {back && (
        <div className="fl-sendback">
          <div>
            <b>{back.proposedBy}</b> proposes going back to the <b>{FLOOR[back.floor].title}</b> floor{back.reason ? `: ${back.reason}` : '.'}
          </div>
          <div className="fl-sbrow">
            <button className="btn small primary" onClick={() => api.act({ do: 'sendback.confirm' }).catch(report)}>Confirm</button>
            <select value={pick} onChange={(e) => setPick(e.target.value as Level)} aria-label="Another floor">
              <option value="">another floor…</option>
              {floors.filter((l) => l !== back.floor).map((l) => <option key={l} value={l}>{FLOOR[l].title}</option>)}
            </select>
            <button className="btn small" disabled={!pick} onClick={() => api.act({ do: 'sendback.confirm', floor: pick }).then(() => setPick(''), report)}>Go there</button>
            <button className="btn small ghost" onClick={() => api.act({ do: 'sendback.dismiss' }).catch(report)}>Stay</button>
          </div>
        </div>
      )}
      {agenda.length ? (
        <ol className="fl-agendalist">
          {agenda.map((a, k) => (
            <li key={`${k}${a.item}`} className={a.done ? 'done' : ''}>
              <span className="bx">{a.done ? '✓' : ''}</span>
              <span>{a.item}</span>
              {a.who && <small>{a.who}</small>}
            </li>
          ))}
        </ol>
      ) : (
        <p className="muted">No agenda yet: the moderator sets one after the first pause.</p>
      )}
      {invites.length > 0 && (
        <div className="fl-invites">
          {invites.map((i) => (
            <div key={i.person} title={i.why}>
              <span>{i.cat ? '🐈' : '✉'}</span>
              <b>{i.person}</b>
              <small>{i.cat ? 'sends their cat' : 'invited'}{i.why ? ` · ${i.why}` : ''}</small>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function SpecSection({ level, name, items }: { level: Level; name: string; items: string[] }) {
  const [draft, setDraft] = useState('');
  return (
    <div className="fl-sec">
      <div className="fl-sh">
        <span className={`st${items.length ? ' full' : ''}`} />
        {name}
      </div>
      {items.map((i) => (
        <div key={i} className="fl-item">
          <span>{i}</span>
          <button title="Remove" onClick={() => api.act({ do: 'spec', level, section: name, remove: i }).catch(report)}>×</button>
        </div>
      ))}
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (!draft.trim()) return;
          api.act({ do: 'spec', level, section: name, add: draft }).then(() => setDraft(''), report);
        }}
      >
        <input className="fl-add" placeholder={`Add to ${name.toLowerCase()}…`} value={draft} onChange={(e) => setDraft(e.target.value)} />
      </form>
    </div>
  );
}
