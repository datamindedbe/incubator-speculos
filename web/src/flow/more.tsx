// The Details page of a feature: progress on every floor, its specs, its
// decisions, and monitoring (the wave over the floors, who was in when, time
// and tokens, an activity log). Plus the Monitoring overview of all features.
import { useEffect, useMemo, useState } from 'react';
import { api, report } from '../api';
import { LEVELS, type Feature, type Level, type Rates } from '../types';
import { Face, Icon, Lamps } from './faces';
import { go, type Live } from './FlowApp';
import { DecisionDetail, FilesSection, SpecSections } from './edit';
import { Md } from './md';
import { RolesList } from './roles';
import { drLabel, eur, scrubNames, shownName, FLOOR_COLOR, FLOOR_NAME, floorHistory, floorInfo, floorsOf, gateOf, isAdr, kindOf, lampsOf, needOf, num } from './util';

interface Activity {
  events: { t: string | number; actor: string; kind: string; floor?: Level | null; text: string; ms?: number; tokens?: number }[];
  floors: {
    floor: Level;
    entered?: string | number | null;
    left?: string | number | null;
    laps?: number;
    humanSeconds?: number;
    agentTokens?: number;
    people?: string[];
    agents?: string[];
    roomSeconds?: number;
    peopleEur?: number;
    agentEur?: number;
    estimated?: boolean;
  }[];
  totals: { humanSeconds?: number; agentTokens?: number; laps?: number; elapsedSeconds?: number; roomSeconds?: number; peopleEur?: number; agentEur?: number; eur?: number; estimated?: boolean };
  rates?: Rates;
}

/** The server's activity for a feature, or one built from the transcript while the endpoint is not there. */
function useActivity(f: Feature, live: Live): { data: Activity; live: boolean } {
  const [server, setServer] = useState<Activity | null>(null);
  useEffect(() => {
    let cancelled = false;
    api
      .activity(f.number)
      .then((j) => !cancelled && setServer(j && Array.isArray(j.events) ? (j as unknown as Activity) : null))
      .catch(() => !cancelled && setServer(null));
    return () => {
      cancelled = true;
    };
  }, [f.number, live.transcript.length, f.level]);
  const fallback = useMemo(() => fromTranscript(f, live), [f, live]);
  const shown = useMemo(() => (server ? clean(server) : null), [server]);
  return shown ? { data: shown, live: true } : { data: clean(fallback), live: false };
}

/** Never show the preparing agent's internal names: it is the Moderator. */
function clean(a: Activity): Activity {
  return {
    ...a,
    events: a.events.map((e) => ({ ...e, actor: shownName(e.actor), text: scrubNames(e.text) })),
    floors: a.floors.map((x) => ({ ...x, agents: x.agents && [...new Set(x.agents.map(shownName))], people: x.people?.filter((p) => shownName(p) === p) })),
  };
}

function fromTranscript(f: Feature, live: Live): Activity {
  const per = new Map<Level, { people: Set<string>; agents: Set<string>; humanSeconds: number; entered?: number; left?: number; laps: number }>();
  const events: Activity['events'] = [];
  let cur: number | null = null;
  let level: Level = 'idea';
  const byName = (n: string) => LEVELS.find((l) => FLOOR_NAME[l].toLowerCase() === n.toLowerCase());
  const enter = (l: Level, at: number) => {
    const prev = per.get(level);
    if (prev && l !== level) prev.left = at;
    level = l;
    const e = per.get(l) ?? { people: new Set<string>(), agents: new Set<string>(), humanSeconds: 0, laps: 0 };
    e.entered ??= at;
    e.laps++;
    per.set(l, e);
  };
  for (const s of live.transcript) {
    // A line says whose room it was in; older lines only by the "Feature N" lines before them.
    if (s.feature != null) cur = s.feature;
    if (s.source === 'speculos') {
      const nf = s.text.match(/^(?:New feature|Feature) (\d+)/);
      if (nf) {
        cur = Number(nf[1]);
        if (cur === f.number) {
          const on = s.text.match(/on the (\w+) floor/);
          enter((on && byName(on[1])) || 'idea', s.at);
        }
      } else if (cur === f.number) {
        const m = s.text.match(/^(?:Down to|Sent back to|Up to) the (\w+) (?:floor|level)/);
        if (m && byName(m[1])) enter(byName(m[1])!, s.at);
      }
      if (cur === f.number) events.push({ t: s.at, actor: 'SpeculOS', kind: 'event', floor: level, text: s.text });
      continue;
    }
    if (cur !== f.number) continue;
    const k = kindOf(s);
    if (k === 'tool') continue;
    const e = per.get(level) ?? { people: new Set<string>(), agents: new Set<string>(), humanSeconds: 0, laps: 1 };
    if (k === 'person') {
      e.people.add(s.speaker);
      e.humanSeconds += Math.max(2, s.text.split(/\s+/).length / 2.5);
    } else e.agents.add(s.speaker);
    per.set(level, e);
    events.push({ t: s.at, actor: s.speaker, kind: k === 'person' ? 'human' : k === 'mod' ? 'moderator' : 'agent', floor: level, text: s.text });
  }
  const floors = [...per.entries()].map(([floor, e]) => ({ floor, entered: e.entered ?? null, left: e.left ?? null, laps: e.laps, humanSeconds: e.humanSeconds, people: [...e.people], agents: [...e.agents] }));
  const humanSeconds = floors.reduce((a, x) => a + (x.humanSeconds ?? 0), 0);
  const first = events[0]?.t;
  return { events, floors, totals: { humanSeconds, laps: floors.reduce((a, x) => a + (x.laps ?? 0), 0), elapsedSeconds: first ? (Date.now() - Number(first)) / 1000 : 0 } };
}

const minutes = (s?: number) => (s === undefined ? '–' : s < 60 ? `${Math.round(s)} s` : s < 3600 ? `${Math.round(s / 60)} min` : `${(s / 3600).toFixed(1)} h`);
const tokens = (n?: number) => (n === undefined ? '–' : n >= 1000 ? `${(n / 1000).toFixed(1)}k` : String(n));
const when = (t?: string | number | null) => (t === undefined || t === null || t === '' ? '' : new Date(typeof t === 'number' ? t : t).toLocaleString([], { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' }));

const SECTIONS = ['Progress', 'Specs', 'Decisions', 'Files', 'Monitoring'] as const;

export function Details({ f, live, focus }: { f: Feature; live: Live; focus?: 'monitor' }) {
  const floors = floorsOf(live.settings);
  const { data, live: fromServer } = useActivity(f, live);
  useEffect(() => {
    if (focus === 'monitor') document.getElementById('fw-sec-monitoring')?.scrollIntoView({ behavior: 'smooth' });
  }, [focus]);
  return (
    <div className="fw-session">
      <div className="fw-bighead">
        <button className="fw-iconbtn" onClick={() => go(`f/${f.number}`)} title="Back to the session" aria-label="Back to the session">
          <Icon name="left" />
        </button>
        <h3>
          <span className="fw-muted">{num(f.number)}</span> {f.title}
        </h3>
        <Lamps lamps={lampsOf(f, floors)} floors={floors} />
        <span className="fw-sp" />
        {SECTIONS.map((s) => (
          <button key={s} className="fw-quietlink" onClick={() => document.getElementById(`fw-sec-${s.toLowerCase()}`)?.scrollIntoView({ behavior: 'smooth' })}>
            {s}
          </button>
        ))}
      </div>
      <div className="fw-bigbody fw-details">
        {f.why && <Md className="fw-lead" text={f.why} />}
        <Progress f={f} floors={floors} data={data} live={live} />
        <SpecsSection f={f} floors={floors} />
        <DecisionsSection f={f} live={live} />
        <section id="fw-sec-files">
          <h4 className="fw-sec">Files</h4>
          <FilesSection f={f} floors={floors} />
        </section>
        <Monitoring f={f} live={live} floors={floors} data={data} fromServer={fromServer} />
      </div>
    </div>
  );
}

function Progress({ f, floors, data, live }: { f: Feature; floors: Level[]; data: Activity; live: Live }) {
  const at = floors.indexOf(f.level);
  return (
    <section id="fw-sec-progress">
      <h4 className="fw-sec">Progress</h4>
      <div className="fw-progress">
        {floors.map((l, i) => {
          const g = gateOf(f, l);
          const fl = data.floors.find((x) => x.floor === l);
          const state = f.status === 'done' || i < at ? 'passed' : i === at ? 'here' : 'later';
          return (
            <div key={l} className={`fw-pfloor ${state}`}>
              <div className="fw-pfhead">
                <i className="fw-swatch" style={{ background: FLOOR_COLOR[l] }} />
                <b>{FLOOR_NAME[l]}</b>
                <span className="fw-muted">{state === 'passed' ? 'gate passed' : state === 'here' ? 'here now' : 'not yet'}</span>
                <span className="fw-sp" />
                <span className={g.green ? 'fw-oktext' : 'fw-muted'}>
                  {g.ok}/{g.of}
                </span>
              </div>
              {fl?.entered && (
                <div className="fw-muted fw-small">
                  Entered {when(fl.entered)}
                  {fl.left ? ` · left ${when(fl.left)}` : ''}
                  {fl.laps && fl.laps > 1 ? ` · ${fl.laps} laps` : ''}
                </div>
              )}
              {state !== 'later' && g.missing.length > 0 && (
                <ul className="fw-needs">
                  {g.missing.map((m) => (
                    <li key={m.what}>
                      <span className="fw-needdot" />
                      <span className="fw-xx">{m.needed ?? needOf(m.what).text}</span>
                    </li>
                  ))}
                </ul>
              )}
              {g.ok > 0 && <div className="fw-muted fw-small">{g.ok} done</div>}
              <div className="fw-sublabel">Roles</div>
              <RolesList f={f} level={l} live={live} editable={f.status === 'open'} />
            </div>
          );
        })}
      </div>
    </section>
  );
}

function SpecsSection({ f, floors }: { f: Feature; floors: Level[] }) {
  const [open, setOpen] = useState<Level | null>(null);
  return (
    <section id="fw-sec-specs">
      <h4 className="fw-sec">Specs</h4>
      {floors.map((l) => {
        const fl = floorInfo(f, l);
        const n = fl?.sections.reduce((a, [, i]) => a + i.length, 0) ?? 0;
        return (
          <div key={l}>
            <button className="fw-specrow fw-plainbtn" onClick={() => setOpen(open === l ? null : l)} aria-expanded={open === l}>
              <i className="fw-swatch" style={{ background: FLOOR_COLOR[l] }} />
              <span className="fw-xx">
                {FLOOR_NAME[l]} <span className="fw-muted">· {fl?.spec}</span>
              </span>
              <span className="fw-muted">{n ? `${n} lines` : 'empty'}</span>
              <Icon name={open === l ? 'down' : 'right'} size={15} className="fw-muted" />
            </button>
            {open === l && (
              <div className="fw-spec fw-specopen">
                <SpecSections f={f} level={l} editable={f.status === 'open'} />
              </div>
            )}
          </div>
        );
      })}
    </section>
  );
}

function DecisionsSection({ f, live }: { f: Feature; live: Live }) {
  const [open, setOpen] = useState<number | null>(null);
  const openD = live.decisions.find((d) => d.number === open);
  const ds = live.decisions.filter((d) => d.feature === f.number).sort((a, b) => a.number - b.number);
  return (
    <section id="fw-sec-decisions">
      <h4 className="fw-sec">Decisions</h4>
      {ds.length === 0 && <p className="fw-muted">None yet.</p>}
      <ul className="fw-decs big">
        {ds.map((d) => (
          <li key={d.number}>
            <span className={isAdr(d) ? 'fw-adrlabel' : 'fw-drlabel'}>{drLabel(d)}</span>
            <div className="fw-xx">
              <div>
                <button className="fw-plainbtn" onClick={() => setOpen(d.number)}>
                  {d.title}
                </button>{' '}
                <span className="fw-muted">· {d.status}{d.level ? ` · ${FLOOR_NAME[d.level]}` : ''}</span>
              </div>
              {!isAdr(d) && d.promoteSuggested && <div className="fw-muted">Moderator: {d.promoteSuggested}</div>}
              <div className="fw-rowacts">
                {isAdr(d) ? (
                  <>
                    <a className="fw-link" href={`#/rules/${d.number}`}>
                      Open in Rules
                    </a>
                    <button className="fw-quietlink" onClick={() => api.demote(d.number).catch(report)}>
                      Make it a DR again
                    </button>
                  </>
                ) : (
                  <>
                    <button className="fw-link" onClick={() => api.promote(d.number).catch(report)}>
                      Promote to ADR
                    </button>
                    {d.promoteSuggested && (
                      <button className="fw-quietlink" onClick={() => api.demote(d.number).catch(report)}>
                        Keep as DR
                      </button>
                    )}
                  </>
                )}
              </div>
            </div>
          </li>
        ))}
      </ul>
      {openD && <DecisionDetail d={openD} onClose={() => setOpen(null)} />}
    </section>
  );
}

function Monitoring({ f, live, floors, data, fromServer }: { f: Feature; live: Live; floors: Level[]; data: Activity; fromServer: boolean }) {
  const kinds = [...new Set(data.events.map((e) => e.kind))];
  const [kind, setKind] = useState<string>('all');
  const events = data.events.filter((e) => kind === 'all' || e.kind === kind).slice(-60).reverse();
  return (
    <section id="fw-sec-monitoring">
      <h4 className="fw-sec">Monitoring</h4>
      <div className="fw-card fw-pad">
        <Timeline f={f} live={live} floors={floors} data={data} />
      </div>
      <div className="fw-stats">
        {data.totals.eur !== undefined && (
          <div>
            <span className="fw-label">Spent so far</span>
            <b>{eur(data.totals.eur, data.totals.estimated)}</b>
            <span className="fw-spendsplit">
              <span className="p">people {eur(data.totals.peopleEur)}</span>
              <span className="fw-muted"> · </span>
              <span className="a">agents {eur(data.totals.agentEur, data.totals.estimated)}</span>
            </span>
          </div>
        )}
        <div>
          <span className="fw-label">Human time</span>
          <b>{minutes(data.totals.humanSeconds)}</b>
          {!fromServer ? <span className="fw-muted">estimated from what people said</span> : data.totals.roomSeconds !== undefined && <span className="fw-muted">spoken · in the room {minutes(data.totals.roomSeconds)}</span>}
        </div>
        <div>
          <span className="fw-label">Agent tokens</span>
          <b>{tokens(data.totals.agentTokens)}</b>
          {data.totals.agentTokens === undefined && <span className="fw-muted">{fromServer ? `agent time ${minutes((data.totals as { agentMs?: number }).agentMs !== undefined ? (data.totals as { agentMs?: number }).agentMs! / 1000 : undefined)}` : 'not reported yet'}</span>}
        </div>
        <div>
          <span className="fw-label">Laps</span>
          <b>{data.totals.laps ?? '–'}</b>
          <span className="fw-muted">elapsed {minutes(data.totals.elapsedSeconds)}</span>
        </div>
      </div>
      <table className="fw-table">
        <thead>
          <tr>
            <th>Floor</th>
            <th>Who was in</th>
            <th>In the room</th>
            <th>Spoke</th>
            <th>Agent tokens</th>
            {fromServer && <th className="fw-num-col">People</th>}
            {fromServer && <th className="fw-num-col">Agents</th>}
          </tr>
        </thead>
        <tbody>
          {floors.map((l) => {
            const e = data.floors.find((x) => x.floor === l);
            return (
              <tr key={l}>
                <td>
                  <i className="fw-swatch" style={{ background: FLOOR_COLOR[l] }} /> {FLOOR_NAME[l]}
                </td>
                <td>
                  {e?.people?.length ? (
                    <span className="fw-facelist">
                      {e.people.map((p) => (
                        <span key={p}>
                          <Face name={p} small /> {p}
                        </span>
                      ))}
                    </span>
                  ) : (
                    <span className="fw-muted">{e?.agents?.length ? 'agents only' : 'nobody yet'}</span>
                  )}
                </td>
                <td>{e ? minutes(e.roomSeconds) : '–'}</td>
                <td>{e ? minutes(e.humanSeconds) : '–'}</td>
                <td>{tokens(e?.agentTokens)}</td>
                {fromServer && <td className="fw-num-col fw-spendp">{e ? eur(e.peopleEur ?? 0) : '–'}</td>}
                {fromServer && <td className="fw-num-col fw-spenda">{e ? eur(e.agentEur ?? 0, e.estimated) : '–'}</td>}
              </tr>
            );
          })}
        </tbody>
        {fromServer && (
          <tfoot>
            <tr>
              <td>Total</td>
              <td className="fw-muted">{eur(data.totals.eur, data.totals.estimated)}</td>
              <td>{minutes(data.totals.roomSeconds)}</td>
              <td>{minutes(data.totals.humanSeconds)}</td>
              <td>{tokens(data.totals.agentTokens)}</td>
              <td className="fw-num-col fw-spendp">{eur(data.totals.peopleEur)}</td>
              <td className="fw-num-col fw-spenda">{eur(data.totals.agentEur, data.totals.estimated)}</td>
            </tr>
          </tfoot>
        )}
      </table>
      {fromServer && data.rates && <RatesNote r={data.rates} estimated={!!data.totals.estimated} />}
      <div className="fw-loghead">
        <span className="fw-label">Activity</span>
        <span className="fw-sp" />
        <div className="fw-seg">
          {['all', ...kinds].map((k) => (
            <button key={k} className={kind === k ? 'cur' : ''} onClick={() => setKind(k)}>
              {k}
            </button>
          ))}
        </div>
      </div>
      <table className="fw-table fw-log">
        <tbody>
          {events.map((e, i) => (
            <tr key={`${e.t}${i}`}>
              <td className="fw-time">{when(e.t)}</td>
              <td>{e.actor}</td>
              <td className="fw-muted">
                {e.kind}
                {e.floor ? ` · ${FLOOR_NAME[e.floor]}` : ''}
              </td>
              <td className="fw-logtext">{e.text}</td>
              <td className="fw-muted fw-num-col">
                {e.ms !== undefined ? `${(e.ms / 1000).toFixed(1)} s` : ''}
                {e.tokens !== undefined ? ` · ${tokens(e.tokens)} tok` : ''}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {events.length === 0 && <p className="fw-muted">Nothing logged yet.</p>}
    </section>
  );
}

/** How the spend is counted, under the table. */
function RatesNote({ r, estimated }: { r: Rates; estimated: boolean }) {
  return (
    <p className="fw-muted fw-small fw-ratesnote">
      People: {eur(r.peopleEurPerDay)} a day of {r.hoursPerDay} h ({eur(r.peopleEurPerDay / (r.hoursPerDay || 1))} an hour) each, for all the time the room was on the floor. Agents: their tokens at their model's price, $1 = {eur(r.usdToEur)}.
      {estimated && ' ≈ marks a cost estimated at Sonnet prices for a model without a known price.'}
    </p>
  );
}

/** Floor moves from the server's log, oldest first. */
function moves(data: Activity): { at: number; level: Level; back?: boolean }[] | undefined {
  const out = data.events
    .filter((e) => e.kind === 'move' && e.floor)
    .map((e) => ({ at: ms(e.t), level: e.floor as Level, back: /back|up/i.test(e.text) }))
    .sort((a, b) => a.at - b.at);
  return out.length ? out : undefined;
}

const ms = (t: string | number | null | undefined) => (typeof t === 'number' ? t : t ? Date.parse(t) : NaN);
const clock = (t: number) => new Date(t).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
export const span = (s: number) => {
  const m = Math.round(s / 60);
  if (m < 1) return `${Math.max(1, Math.round(s))} s`;
  if (m < 60) return `${m} m`;
  const h = Math.floor(m / 60);
  return m % 60 ? `${h} h ${m % 60} m` : `${h} h`;
};

interface Seg {
  level: Level;
  from: number;
  to: number;
}
interface Mark {
  at: number;
  level: Level;
  kind: 'join' | 'agent' | 'gate' | 'back';
  text: string;
}

/** Where the feature was when, the ideal path, and the moments worth a dot. */
function timelineOf(f: Feature, floors: Level[], data: Activity, transcript: Live['transcript'], now: number) {
  const pts = (moves(data) ?? floorHistory(f, transcript)).filter((p) => floors.includes(p.level) && !Number.isNaN(p.at));
  const first = data.events.map((e) => ms(e.t)).find((t) => !Number.isNaN(t));
  if (!pts.length || (first !== undefined && first < pts[0].at)) pts.unshift({ at: first ?? now, level: pts[0]?.level ?? floors[0] });
  for (let i = pts.length - 1; i > 0; i--) if (pts[i].level === pts[i - 1].level) pts.splice(i, 1);
  const end = f.status === 'done' ? Math.max(pts[pts.length - 1].at, ...data.events.map((e) => ms(e.t)).filter((t) => !Number.isNaN(t))) : now;
  const segs: Seg[] = pts.map((p, i) => ({ level: p.level, from: p.at, to: i + 1 < pts.length ? pts[i + 1].at : end }));
  // Ideal: straight down, every floor once, entered when it was first reached;
  // floors not reached yet at the pace so far.
  const firstAt = new Map<Level, number>();
  for (const s of segs) if (!firstAt.has(s.level)) firstAt.set(s.level, s.from);
  const reached = floors.filter((l) => firstAt.has(l));
  const lastReached = reached[reached.length - 1];
  const t0 = segs[0].from;
  const pace = Math.max(10 * 60_000, (end - t0) / Math.max(1, reached.length));
  const ideal: { at: number; level: Level }[] = [];
  let t = t0;
  for (const l of floors) {
    const known = firstAt.get(l);
    t = known !== undefined && floors.indexOf(l) <= floors.indexOf(lastReached) ? Math.max(t, known) : t + pace;
    ideal.push({ at: t, level: l });
  }
  const people = new Set(data.floors.flatMap((x) => x.people ?? []));
  const marks: Mark[] = [];
  const seen = new Set<string>();
  const levelAt = (at: number) => [...segs].reverse().find((s) => s.from <= at)?.level ?? segs[0].level;
  for (const e of data.events) {
    const at = ms(e.t);
    if (Number.isNaN(at)) continue;
    if (e.kind === 'agent' || (e.kind === 'turn' && !people.has(e.actor) && e.actor !== 'Moderator' && e.actor !== 'SpeculOS')) {
      if (e.kind === 'agent') marks.push({ at, level: e.floor ?? levelAt(at), kind: 'agent', text: `${e.actor} ran${e.ms ? ` for ${(e.ms / 1000).toFixed(1)} s` : ''}${e.tokens ? ` · ${tokens(e.tokens)} tokens` : ''}` });
    } else if ((e.kind === 'turn' || e.kind === 'human') && people.has(e.actor) && !seen.has(e.actor)) {
      seen.add(e.actor);
      marks.push({ at, level: e.floor ?? levelAt(at), kind: 'join', text: `${e.actor} joined` });
    }
  }
  segs.slice(1).forEach((s, i) => {
    const prev = segs[i].level;
    const down = floors.indexOf(s.level) > floors.indexOf(prev);
    marks.push({ at: s.from, level: s.level, kind: down ? 'gate' : 'back', text: down ? `Gate passed: ${FLOOR_NAME[prev]} to ${FLOOR_NAME[s.level]}` : `Sent back to ${FLOOR_NAME[s.level]}` });
  });
  marks.sort((a, b) => a.at - b.at);
  const t1 = Math.max(end, ideal[ideal.length - 1].at, t0 + 60_000);
  return { segs, ideal, marks, t0, t1, end, single: new Set(segs.map((s) => s.level)).size === 1 };
}

function ticks(t0: number, t1: number, end: number): { at: number; label: string }[] {
  const out = [{ at: t0, label: clock(t0) }];
  const steps = [5, 10, 15, 30, 60, 120, 240, 480, 1440].map((m) => m * 60_000);
  const step = steps.find((s) => (t1 - t0) / s <= 4) ?? steps[steps.length - 1];
  for (let t = Math.ceil((t0 + step / 2) / step) * step; t < t1 - step / 2; t += step) if (Math.abs(t - end) > step / 2) out.push({ at: t, label: clock(t) });
  out.push({ at: end, label: end >= Date.now() - 60_000 ? 'now' : clock(end) });
  if (t1 - end > step / 2) out.push({ at: t1, label: `+${span((t1 - end) / 1000)}` });
  return out;
}

const MARK_ICON: Record<Mark['kind'], 'plus' | 'spark' | 'check' | 'up'> = { join: 'plus', agent: 'spark', gate: 'check', back: 'up' };

function Timeline({ f, live, floors, data }: { f: Feature; live: Live; floors: Level[]; data: Activity }) {
  const [now] = useState(() => Date.now());
  const [all, setAll] = useState(false);
  const tl = useMemo(() => timelineOf(f, floors, data, live.transcript, now), [f, floors, data, live.transcript, now]);
  const { segs, ideal, marks, t0, t1, end } = tl;
  const x = (t: number) => (100 * (t - t0)) / (t1 - t0);
  const y = (l: Level) => (100 * floors.indexOf(l)) / Math.max(1, floors.length - 1);
  const people = new Set(marks.filter((m) => m.kind === 'join').map((m) => m.text));
  const runs = marks.filter((m) => m.kind === 'agent').length;
  const shown = all ? marks : marks.filter((m) => m.kind !== 'agent').concat(marks.filter((m) => m.kind === 'agent').slice(-3)).sort((a, b) => a.at - b.at);
  return (
    <div className="fw-timeline">
      {tl.single ? (
        <p className="fw-tlsentence">
          On <b style={{ color: FLOOR_COLOR[segs[0].level] }}>{FLOOR_NAME[segs[0].level]}</b> for {span((end - t0) / 1000)} · {people.size} {people.size === 1 ? 'person' : 'people'} · {runs} agent {runs === 1 ? 'run' : 'runs'}
        </p>
      ) : (
        <div className="fw-tlchart">
          <div className="fw-tlfloors">
            {floors.map((l) => (
              <span key={l} style={{ top: `${y(l)}%`, color: FLOOR_COLOR[l] }}>
                {FLOOR_NAME[l]}
              </span>
            ))}
          </div>
          <div className="fw-tlplot">
            <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
              {floors.map((l) => (
                <line key={l} x1={0} x2={100} y1={y(l)} y2={y(l)} className="fw-tlgrid" vectorEffect="non-scaling-stroke" />
              ))}
              <line x1={x(end)} x2={x(end)} y1={0} y2={100} className="fw-tlnow" vectorEffect="non-scaling-stroke" />
              <polyline className="fw-tlideal" vectorEffect="non-scaling-stroke" points={ideal.flatMap((p, i) => (i ? [`${x(p.at)},${y(ideal[i - 1].level)}`, `${x(p.at)},${y(p.level)}`] : [`${x(p.at)},${y(p.level)}`])).join(' ')} />
              {segs.map((s, i) => (
                <g key={i}>
                  {i > 0 && <line x1={x(s.from)} x2={x(s.from)} y1={y(segs[i - 1].level)} y2={y(s.level)} className="fw-tlstep" vectorEffect="non-scaling-stroke" />}
                  <line x1={x(s.from)} x2={x(s.to)} y1={y(s.level)} y2={y(s.level)} stroke={FLOOR_COLOR[s.level]} className="fw-tlseg" vectorEffect="non-scaling-stroke" />
                </g>
              ))}
            </svg>
            {marks.map((m, i) => (
              <span key={i} className={`fw-tlmark ${m.kind}`} style={{ left: `${x(m.at)}%`, top: `${y(m.level)}%` }} title={`${clock(m.at)} · ${m.text}`} />
            ))}
          </div>
          <div className="fw-tlaxis">
            {ticks(t0, t1, end).map((t, i) => (
              <span key={i} style={{ left: `${x(t.at)}%` }} className={t.label === 'now' ? 'now' : ''}>
                {t.label}
              </span>
            ))}
          </div>
          <div className="fw-tlkey fw-muted">
            <span>
              <i className="fw-tlkline" /> where it was
            </span>
            <span>
              <i className="fw-tlkline ideal" /> straight down
            </span>
            <span>
              <i className="fw-tlmark join" /> joined
            </span>
            <span>
              <i className="fw-tlmark agent" /> agent ran
            </span>
            <span>
              <i className="fw-tlmark gate" /> gate passed
            </span>
          </div>
        </div>
      )}
      <ul className="fw-tllist">
        {[
          ...segs.map((s) => ({ at: s.from, el: (
            <>
              <i className="fw-swatch" style={{ background: FLOOR_COLOR[s.level] }} />
              <span className="fw-xx">
                {FLOOR_NAME[s.level]} <span className="fw-muted">for {span((s.to - s.from) / 1000)}</span>
              </span>
            </>
          ) })),
          ...shown
            .filter((m) => m.kind !== 'gate' && m.kind !== 'back')
            .map((m) => ({ at: m.at, el: (
              <>
                <Icon name={MARK_ICON[m.kind]} size={14} className="fw-muted" />
                <span className="fw-xx fw-muted">{m.text}</span>
              </>
            ) })),
        ]
          .sort((p, q) => p.at - q.at)
          .map((it, i) => (
            <li key={i}>
              <span className="fw-time">{clock(it.at)}</span>
              {it.el}
            </li>
          ))}
      </ul>
      {runs > 3 && (
        <button className="fw-quietlink" onClick={() => setAll(!all)}>
          {all ? 'Fewer agent runs' : `Show all ${runs} agent runs`}
        </button>
      )}
    </div>
  );
}

/** A small line for the Monitoring overview: where the feature was over time. */
export function Wave({ f, live }: { f: Feature; live: Live }) {
  const floors = floorsOf(live.settings);
  const pts = floorHistory(f, live.transcript).filter((p) => floors.includes(p.level));
  if (!pts.length) return null;
  const t0 = pts[0].at;
  const t1 = Math.max(Date.now(), t0 + 60_000);
  const x = (t: number) => (100 * (t - t0)) / (t1 - t0);
  const y = (l: Level) => 6 + (88 * floors.indexOf(l)) / Math.max(1, floors.length - 1);
  return (
    <div className="fw-minwave">
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
        {floors.map((l) => (
          <line key={l} x1={0} x2={100} y1={y(l)} y2={y(l)} className="fw-tlgrid" vectorEffect="non-scaling-stroke" />
        ))}
        {pts.map((p, i) => (
          <g key={i}>
            {i > 0 && <line x1={x(p.at)} x2={x(p.at)} y1={y(pts[i - 1].level)} y2={y(p.level)} className="fw-tlstep" vectorEffect="non-scaling-stroke" />}
            <line x1={x(p.at)} x2={x(pts[i + 1]?.at ?? t1)} y1={y(p.level)} y2={y(p.level)} stroke={FLOOR_COLOR[p.level]} className="fw-tlseg" vectorEffect="non-scaling-stroke" />
          </g>
        ))}
      </svg>
      <span className="fw-muted fw-small">{span((t1 - t0) / 1000)} so far</span>
    </div>
  );
}

export function MonitorPage({ live }: { live: Live }) {
  const floors = floorsOf(live.settings);
  const features = [...live.features].sort((a, b) => b.number - a.number);
  return (
    <div className="fw-wrap">
      <div className="fw-big">Monitoring</div>
      <div className="fw-muted fw-intro">How each feature moved over the floors, who was in, and the time spent. Pick one for the full picture.</div>
      <div className="fw-board">
        {features.map((f) => (
          <a key={f.number} className="fw-card fw-fc" href={`#/f/${f.number}/monitor`}>
            <div className="fw-ft">
              <span className="fw-muted">{num(f.number)}</span> {f.title}
            </div>
            <div className="fw-row2">
              <Lamps lamps={lampsOf(f, floors)} floors={floors} />
            </div>
            <Wave f={f} live={live} />
            {f.spend && (
              <span className="fw-small">
                {eur(f.spend.total, f.spend.estimated)} <span className="fw-muted">spent ·</span> <span className="fw-spendp">people {eur(f.spend.people)}</span> <span className="fw-muted">·</span> <span className="fw-spenda">agents {eur(f.spend.agents, f.spend.estimated)}</span>
              </span>
            )}
          </a>
        ))}
      </div>
      {features.length === 0 && <div className="fw-muted">No features yet.</div>}
    </div>
  );
}
