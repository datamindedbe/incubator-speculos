// Shared helpers for the flow UI: floors, lamps, names and faces.
import { LEVELS, type Decision, type Feature, type FloorInfo, type Level, type Model, type ModeratorStyle, type Segment, type Settings, type Spend } from '../types';

export const FLOOR_NAME: Record<Level, string> = {
  idea: 'Idea',
  domain: 'Domain',
  context: 'Context',
  container: 'Container',
  component: 'Component',
  code: 'Code',
};
export const FLOOR_COLOR: Record<Level, string> = {
  idea: '#f59e0b',
  domain: '#ec4899',
  context: '#8b5cf6',
  container: '#3b82f6',
  component: '#06b6d4',
  code: '#10b981',
};
export const DEFAULT_FLOORS: Level[] = ['idea', 'context', 'container', 'code'];

/** The floors features stop at. */
export function floorsOf(settings: Settings | null): Level[] {
  const on = settings?.floors?.length ? settings.floors : DEFAULT_FLOORS;
  return LEVELS.filter((l) => on.includes(l));
}

export const floorInfo = (f: Feature, l: Level): FloorInfo | undefined => f.floors?.find((x) => x.level === l);

export type Lamp = 'on' | 'here' | 'wait' | 'bad' | 'off';

/** Waiting invites (in person) for this feature. */
export const waitingInvites = (f: Feature) => (f.invites ?? []).filter((i) => !i.cat);

/** One lamp per floor: done, here, waits for a human, not yet. */
export function lampsOf(f: Feature, floors: Level[]): Lamp[] {
  if (f.status === 'done') return floors.map(() => 'on');
  const at = floors.indexOf(f.level) >= 0 ? floors.indexOf(f.level) : floors.findIndex((l) => LEVELS.indexOf(l) > LEVELS.indexOf(f.level));
  const waits = !!f.sendBack || waitingInvites(f).length > 0;
  return floors.map((_, i) => (i < at ? 'on' : i === at ? (waits ? 'wait' : 'here') : 'off'));
}

/** One line: why the feature waits, or what happens now. */
export function whyLine(f: Feature): { text: string; waits: boolean } {
  if (f.status === 'done') return { text: 'Done', waits: false };
  if (f.sendBack) return { text: `Back to ${FLOOR_NAME[f.sendBack.floor]}? Waits for a person to confirm`, waits: true };
  const inv = waitingInvites(f);
  if (inv.length) return { text: `${FLOOR_NAME[f.level]} · waits for ${inv.map((i) => i.person).join(', ')}`, waits: true };
  const gate = floorInfo(f, f.level)?.gate ?? [];
  const red = gate.filter((g) => !g.ok);
  if (gate.length && !red.length) return { text: `${FLOOR_NAME[f.level]} gate is green · ready to ride down`, waits: true };
  if (red.length) return { text: `${FLOOR_NAME[f.level]} · needs ${needOf(red[0].what).text.split(':')[0].toLowerCase()}`, waits: false };
  return { text: `${FLOOR_NAME[f.level]} floor`, waits: false };
}

/** The first non-empty line of what the feature is for. */
export const intentOf = (f: Feature) => ((f.why || f.what || '').split('\n').find((l) => l.trim())?.trim() ?? '').replace(/[*_`]/g, '');

export const num = (n: number) => `#${n}`;

export const initials = (n: string) =>
  n
    .replace(/^proxy:/, '')
    .split(/[\s.-]+/)
    .filter(Boolean)
    .map((p) => p[0])
    .join('')
    .slice(0, 2)
    .toUpperCase();
const HUES = ['c1', 'c2', 'c3', 'c4'];
export const hueOf = (n: string) => HUES[[...n].reduce((a, c) => a + c.charCodeAt(0), 0) % HUES.length];

/** True for a crew value that is an agent id rather than a person. */
export const isAgentId = (v: string) => /^[a-z][a-z0-9-]*$/.test(v) || /^(scout|bellboy|moderator)$/i.test(v);

export type PersonState = 'in' | 'invited' | 'cat' | 'not';

/** The people on the feature: in, invited, sent their cat, or not needed on this floor. */
export function peopleIn(f: Feature, level: Level = f.level): { name: string; state: PersonState; why: string }[] {
  const out: { name: string; state: PersonState; why: string }[] = [];
  const add = (name: string, state: PersonState, why = '') => {
    const o = out.find((x) => x.name === name);
    if (!o) out.push({ name, state, why });
    else if (state !== 'not') Object.assign(o, { state, why: why || o.why });
  };
  for (const fl of f.floors ?? [])
    for (const v of Object.values(fl.crew ?? {})) {
      if (!v || isAgentId(v)) continue;
      const here = fl.level === level;
      add(v.replace(/^proxy:/, ''), !here ? 'not' : v.startsWith('proxy:') ? 'cat' : 'in');
    }
  for (const p of f.participants?.[level] ?? []) if (!isAgentId(p)) add(p.replace(/^proxy:/, ''), p.startsWith('proxy:') ? 'cat' : 'in');
  for (const i of f.invites ?? []) if (!i.level || i.level === level) add(i.person, i.cat ? 'cat' : 'invited', i.why);
  const rank: Record<PersonState, number> = { invited: 0, in: 1, cat: 2, not: 3 };
  return out.sort((a, b) => rank[a.state] - rank[b.state]);
}

/** The gate of a floor: how much is ready and what is missing. */
export function gateOf(f: Feature, level: Level) {
  const fl = floorInfo(f, level);
  const gate = fl?.gate ?? [];
  const missing = gate.filter((g) => !g.ok);
  const left = fl?.gateLeft ?? missing.length;
  return { ok: gate.length - left, of: gate.length, missing, green: gate.length > 0 && left === 0 };
}

/** Where a feature was over time, read from SpeculOS's own lines in the transcript. */
export function floorHistory(f: Feature, transcript: Segment[]): { at: number; level: Level; back?: boolean }[] {
  const byName = (n: string) => LEVELS.find((l) => FLOOR_NAME[l].toLowerCase() === n.toLowerCase());
  let cur: number | null = null;
  const out: { at: number; level: Level; back?: boolean }[] = [];
  for (const s of transcript) {
    // A line says whose room it was in; older lines only by the "Feature N" lines before them.
    if (s.feature != null) cur = s.feature;
    if (s.source !== 'speculos') continue;
    const nf = s.text.match(/^(?:New feature|Feature) (\d+)/);
    if (nf) {
      cur = Number(nf[1]);
      if (cur === f.number) {
        const on = s.text.match(/on the (\w+) floor/);
        out.push({ at: s.at, level: (on && byName(on[1])) || 'idea' });
      }
      continue;
    }
    if (cur !== f.number) continue;
    const m = s.text.match(/^(Down to|Sent back to|Up to) the (\w+) (?:floor|level)/);
    const l = m && byName(m[2]);
    if (l) out.push({ at: s.at, level: l, back: m![1] !== 'Down to' });
  }
  if (!out.length || out[out.length - 1].level !== f.level) out.push({ at: Date.now(), level: f.level });
  return out;
}

export const MODERATORS: { id: ModeratorStyle; name: string; label: string; blurb: string }[] = [
  { id: 'jessy', name: 'Jessy', label: 'Vlaming', blurb: 'Polite and hedged. Never pushes.' },
  { id: 'wim', name: 'Wim', label: 'Friendly', blurb: 'Friendly, says what it needs.' },
  { id: 'kris', name: 'Kris', label: 'Hollander', blurb: 'Straight, Dutch-direct. No padding.' },
  { id: 'adrian', name: 'Adrian', label: 'Off the chart', blurb: 'Brutally blunt, but funny. Use with care.' },
];
export const modImg = (s: ModeratorStyle) => `/moderators/${s}.png`;
export const styleOf = (settings: Settings | null): ModeratorStyle => settings?.moderator?.style ?? 'wim';

export type SegKind = 'sys' | 'mod' | 'agent' | 'person' | 'tool';
/** The floor-preparing agent (id bellboy) is the moderator in the UI. */
export const PREP_ID = 'bellboy';
const PREP_NAME = /^(scout|bellboy)$/i;
export function isPrep(s: Segment): boolean {
  return s.source === `agent:${PREP_ID}` || PREP_NAME.test(s.speaker);
}
/** A name as people see it: the preparing agent is the Moderator. */
export function shownName(n: string): string {
  const t = n.trim();
  if (PREP_NAME.test(t)) return 'Moderator';
  const cat = t.match(/^(?:proxy:|cat-)(.+)$/);
  return cat ? `${cat[1][0].toUpperCase()}${cat[1].slice(1)}'s cat` : n;
}
/** Text as people see it: never the internal names of the preparing agent. */
export function scrubNames(t: string): string {
  return t.replace(/\b(scout|bellboy)\b/gi, 'Moderator');
}

export function kindOf(s: Segment): SegKind {
  if (s.tool) return 'tool';
  if (s.source === 'speculos') return 'sys';
  if (s.source === 'agent:moderator' || /^moderator$/i.test(s.speaker) || isPrep(s)) return 'mod';
  if (s.source.startsWith('agent:')) return 'agent';
  return 'person';
}

/** The C4 view that best shows a floor of the model. */
export function viewForFloor(level: Level, model: Model | null): string | null {
  if (!model) return null;
  const sys = model.elements.find((e) => e.kind === 'system' && model.elements.some((c) => c.parent === e.id));
  const cont = model.elements.find((e) => e.kind === 'container' && model.elements.some((c) => c.parent === e.id));
  switch (level) {
    case 'idea':
    case 'context':
      return 'landscape';
    case 'domain':
      return model.contexts?.length ? 'contextmap' : 'landscape';
    case 'container':
      return sys ? `containers:${sys.id}` : 'landscape';
    case 'component':
    case 'code':
      return cont ? `components:${cont.id}` : sys ? `containers:${sys.id}` : 'landscape';
  }
}

export const isC4View = (v: string | null | undefined) => !!v && /^(landscape|context|containers|components|contextmap|domain)(:|$)/.test(v);

/** The name this browser speaks and types as. */
export const myName = () => localStorage.getItem('speculos.name') ?? '';

/** An ADR (a house rule) rather than a feature's decision record. Without a scope, decisions of no feature count as ADRs. */
export const isAdr = (d: Decision) => d.scope === 'architecture';
export const drLabel = (d: Decision) => `${isAdr(d) ? 'ADR' : 'DR'} ${d.number}`;

export type Need = { text: string; fill?: { kind: 'role'; role: string } | { kind: 'section'; section: string } };

/** A gate item in plain language: what is needed, and how to fill it in when the UI can. */
export function needOf(what: string): Need {
  const role = what.match(/^(.+?) is filled$/i);
  if (role) return { text: `${role[1]}: name who does this on this floor`, fill: { kind: 'role', role: role[1] } };
  const sec = what.match(/^(.+?) has at least one item$/i);
  if (sec) return { text: `${sec[1]}: add at least one line to the spec`, fill: { kind: 'section', section: sec[1] } };
  if (/decisions .* accepted/i.test(what)) return { text: 'Accept or reject the open decisions on this floor' };
  return { text: what };
}

/** Euros, calm: cents under €10, whole euros above. */
export function eur(n: number | undefined | null, estimated = false): string {
  if (n === undefined || n === null || !Number.isFinite(n)) return '–';
  const small = Math.abs(n) < 10;
  const text = new Intl.NumberFormat('en-IE', { style: 'currency', currency: 'EUR', minimumFractionDigits: small ? 2 : 0, maximumFractionDigits: small ? 2 : 0 }).format(n);
  return estimated ? `≈${text}` : text;
}

/** All features' spend added up. */
export function totalSpend(features: Feature[]): Spend {
  return features.reduce<Spend>(
    (a, f) => ({
      people: a.people + (f.spend?.people ?? 0),
      agents: a.agents + (f.spend?.agents ?? 0),
      total: a.total + (f.spend?.total ?? 0),
      estimated: a.estimated || !!f.spend?.estimated,
    }),
    { people: 0, agents: 0, total: 0, estimated: false },
  );
}
