// The must-have roles of a floor and who fills them: a person, a person's cat
// (`proxy:Name`), or an agent. Empty roles stand out with "Assign".
import { useId, useMemo, useState } from 'react';
import { api, report } from '../api';
import type { AgentInfo, Feature, Level } from '../types';
import { AgentFace, Face, Icon } from './faces';
import type { Live } from './FlowApp';
import { FLOOR_NAME, floorInfo, isAgentId, kindOf, myName, PREP_ID, shownName } from './util';

type Holder = { kind: 'person' | 'cat' | 'agent' | 'empty'; name: string };

function holderOf(v: string | undefined, agents: AgentInfo[]): Holder {
  if (!v) return { kind: 'empty', name: '' };
  if (v.startsWith('proxy:')) return { kind: 'cat', name: v.slice(6) };
  if (v.startsWith('cat-')) return { kind: 'cat', name: catOwner(v, agents) };
  const a = agents.find((x) => x.agent.id === v);
  if (a) return { kind: 'agent', name: shownName(a.agent.name) };
  if (isAgentId(v)) return { kind: 'agent', name: shownName(v.replace(/-/g, ' ')) };
  return { kind: 'person', name: v };
}

/** Whose cat an agent `cat-<name>` is: from its name ("Jan's cat"), else its id. */
function catOwner(id: string, agents: AgentInfo[]): string {
  const n = agents.find((x) => x.agent.id === id)?.agent.name;
  const m = n?.match(/^(.+?)['’]s cat$/i);
  return m ? m[1] : id.slice(4).replace(/^./, (c) => c.toUpperCase());
}

/** People who have a cat agent to send in their place. */
function catPeople(agents: AgentInfo[], people: Live['people'] = []): string[] {
  const own = agents.filter((a) => a.agent.id.startsWith('cat-')).map((a) => catOwner(a.agent.id, agents));
  return [...new Set([...own, ...people.filter((p) => p.cat).map((p) => p.name)])];
}

/** Everyone the room knows by name: crews, participants, invites, speakers, and this browser's list. */
export function knownPeople(live: Live): string[] {
  const names = new Set<string>();
  try {
    for (const p of JSON.parse(localStorage.getItem('speculos.people') ?? '[]') as string[]) names.add(p);
  } catch {
    /* no list */
  }
  const me = myName();
  if (me) names.add(me);
  for (const f of live.features) {
    for (const fl of f.floors ?? []) for (const v of Object.values(fl.crew ?? {})) if (v && !isAgentId(v)) names.add(v.replace(/^proxy:/, ''));
    for (const ps of Object.values(f.participants ?? {})) for (const p of ps ?? []) if (!isAgentId(p)) names.add(p);
    for (const i of f.invites ?? []) names.add(i.person);
  }
  for (const s of live.transcript) if (kindOf(s) === 'person' && !/^(Speaker\b|Unknown|speaker_)/i.test(s.speaker)) names.add(s.speaker);
  return [...new Set([...names].map((n) => n.replace(/^proxy:/, '').trim()))].filter((n) => n && !isAgentId(n) && shownName(n) === n).sort();
}

/** Agents that may take a role on this floor (the moderator's helpers stay out of it). */
function agentsFor(level: Level, agents: AgentInfo[]): AgentInfo[] {
  return agents.filter((a) => a.agent.enabled && a.agent.id !== 'moderator' && a.agent.id !== PREP_ID && !a.agent.id.startsWith('cat-') && (!a.agent.levels?.length || a.agent.levels.includes(level)));
}

export function RolesList({ f, level, live, editable = true }: { f: Feature; level: Level; live: Live; editable?: boolean }) {
  const fl = floorInfo(f, level);
  const people = useMemo(() => knownPeople(live), [live]);
  if (!fl || !fl.roles.length) return null;
  return (
    <ul className="fw-roles">
      {fl.roles.map((role) => (
        <RoleRow key={role} f={f} level={level} role={role} value={fl.crew?.[role]} live={live} people={people} editable={editable} />
      ))}
    </ul>
  );
}

function RoleRow({ f, level, role, value, live, people, editable }: { f: Feature; level: Level; role: string; value?: string; live: Live; people: string[]; editable: boolean }) {
  const h = holderOf(value, live.agents);
  const [open, setOpen] = useState(false);
  const [name, setName] = useState('');
  const list = useId();
  const set = (who: string) =>
    api
      .act({ do: 'crew', feature: f.number, level, role, who })
      .then(() => (setOpen(false), setName('')), report);
  // A cat takes the seat for its person: seat proxy:Name and send the invite as a cat.
  const sendCat = (person: string) =>
    api
      .act({ do: 'crew', feature: f.number, level, role, who: `proxy:${person}` })
      .then(() => api.act({ do: 'invite', person, why: `${role} on the ${FLOOR_NAME[level]} floor`, cat: true }))
      .then(() => (setOpen(false), setName('')), report);
  const agents = agentsFor(level, live.agents);
  const cats = catPeople(live.agents, live.people);
  const typed = name.trim();
  return (
    <li className={h.kind === 'empty' ? 'empty' : ''}>
      <div className="fw-rolerow">
        <span className="fw-rolename">{role}</span>
        <span className="fw-roleholder">
          {h.kind === 'empty' ? (
            <span className="fw-warntext">nobody yet</span>
          ) : h.kind === 'agent' ? (
            <>
              <AgentFace name={h.name} small />
              <span className="fw-rolewho">
                <span className="fw-ell">{h.name}</span>
                <small className="fw-muted">agent</small>
              </span>
            </>
          ) : h.kind === 'cat' ? (
            <>
              <span className="fw-catface">
                <Face name={h.name} small />
                <i className="fw-catbadge">
                  <Icon name="cat" size={10} />
                </i>
              </span>
              <span className="fw-rolewho">
                <span className="fw-ell">{h.name}'s cat</span>
                <small className="fw-muted">agent for {h.name}</small>
              </span>
            </>
          ) : (
            <>
              <Face name={h.name} small />
              <span className="fw-rolewho">
                <span className="fw-ell">{h.name}</span>
              </span>
            </>
          )}
        </span>
        {editable && (
          <button className={h.kind === 'empty' ? 'fw-link' : 'fw-quietlink'} onClick={() => setOpen(!open)}>
            {open ? 'Cancel' : h.kind === 'empty' ? 'Assign' : 'Change'}
          </button>
        )}
      </div>
      {open && (
        <div className="fw-rolepick">
          <form
            className="fw-fill"
            onSubmit={(e) => {
              e.preventDefault();
              if (typed) set(typed);
            }}
          >
            <input className="fw-input" autoFocus list={list} placeholder="A person's name" value={name} onChange={(e) => setName(e.target.value)} aria-label={`Who is ${role}`} />
            <datalist id={list}>
              {people.map((p) => (
                <option key={p} value={p} />
              ))}
            </datalist>
            <button className="fw-btn fw-primary" disabled={!typed}>
              Assign
            </button>
          </form>
          <div className="fw-rolechips">
            {cats
              .filter((p) => !typed || p.toLowerCase().startsWith(typed.toLowerCase()))
              .map((p) => (
                <button key={`cat${p}`} className="fw-chip" onClick={() => sendCat(p)}>
                  <Icon name="cat" size={12} /> {p}'s cat
                </button>
              ))}
            {!typed &&
              people.slice(0, 6).map((p) => (
                <button key={p} className="fw-chip" onClick={() => set(p)}>
                  {p}
                </button>
              ))}
            {agents.map((a) => (
              <button key={a.agent.id} className="fw-chip" onClick={() => set(a.agent.id)} title={a.agent.role}>
                {shownName(a.agent.name)} (agent)
              </button>
            ))}
            {h.kind !== 'empty' && (
              <button className="fw-chip fw-muted" onClick={() => set('')}>
                Nobody
              </button>
            )}
          </div>
        </div>
      )}
    </li>
  );
}
