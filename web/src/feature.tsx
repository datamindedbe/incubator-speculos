import { useEffect, useState } from 'react';
import { Accordion, Toggle } from 'radix-ui';
import { api } from './api';
import { LEVELS, type AgentInfo, type Decision, type Feature, type Level, type Model, type Session } from './types';
import { Caret, Select } from './ui';
import './feature.css';

/** The C4 level a view key shows. */
export function levelOf(viewKey: string): Level | null {
  const k = viewKey.split(':')[0];
  if (k === 'landscape' || k === 'context') return 'context';
  if (k === 'containers') return 'container';
  if (k === 'components') return 'component';
  if (k === 'code') return 'code';
  return null;
}

const act = (a: Record<string, unknown>) => api.act(a).catch(() => undefined);

/** The feature the room works on: why, level, who takes part, what agents do. */
export function FeatureBar({ feature, viewKey, decisions, agents, thinking, reviewing, session }: {
  feature: Feature | null;
  viewKey: string;
  decisions: Decision[];
  agents: AgentInfo[];
  thinking: boolean;
  reviewing: number | null;
  session: Session | null;
}) {
  const meeting = session && (
    <span className="fb-session" title={`Started ${session.started} UTC. Taking part: ${session.participants.join(', ') || 'nobody yet'}`}>
      Session {session.number} · {session.participants.length} taking part
      <button className="deleg" title="End this session and start a new one" onClick={() => act({ do: 'session' })}>New session</button>
    </span>
  );
  const [draft, setDraft] = useState({ title: '', why: '', what: '' });
  const [starting, setStarting] = useState(false);
  const [brief, setBrief] = useState(false);
  const level = levelOf(viewKey) ?? feature?.level ?? 'context';
  if (!feature || starting) {
    return (
      <div className="feature-bar empty">
        <span className="fb-hint">Say “new feature: … because …”, or type it here:</span>
        <input placeholder="Feature" value={draft.title} onChange={(e) => setDraft({ ...draft, title: e.target.value })} />
        <input className="why" placeholder="Why: the problem and who has it" value={draft.why} onChange={(e) => setDraft({ ...draft, why: e.target.value })} />
        <input className="why" placeholder="What it should do (optional)" value={draft.what} onChange={(e) => setDraft({ ...draft, what: e.target.value })} />
        <button
          className="btn primary"
          disabled={!draft.title.trim() || !draft.why.trim()}
          onClick={() => {
            act({ do: 'feature', ...draft });
            setDraft({ title: '', why: '', what: '' });
            setStarting(false);
          }}
        >
          Start feature
        </button>
        {starting && <button className="btn" onClick={() => setStarting(false)}>Cancel</button>}
        {meeting}
        {thinking && <span className="thinking">thinking…</span>}
      </div>
    );
  }
  const mine = decisions.filter((d) => d.feature === feature.number);
  const at = (l: Level) => mine.filter((d) => d.level === l && d.status === 'accepted').length;
  const who = feature.participants[level] ?? [];
  const agentName = new Map(agents.map((a) => [a.agent.id, a]));
  const running = new Set(agents.filter((a) => a.run.status === 'running').map((a) => a.agent.id));
  const candidates = agents.filter((a) => !who.includes(a.agent.id) && a.agent.runtime === 'llm' && a.agent.on.includes('conversation'));
  return (
    <div className="feature-bar">
      <button className="btn small fb-new" title="Start another feature; this one is closed" onClick={() => setStarting(true)}>New feature</button>
      <div className={`fb-title${brief ? ' open' : ''}`} title={brief ? undefined : 'Show the whole why and what'} onClick={() => setBrief(!brief)}>
        <b>Feature {feature.number}: {feature.title}</b>
        <span className="fb-why">Why: {feature.why}</span>
        <span className="fb-why">{feature.what ? `What: ${feature.what}` : 'What: say what it should do, and it appears here.'}</span>
      </div>
      <OpenPoints feature={feature} level={feature.level} />
      <div className="fb-steps">
      <button className="btn small" onClick={() => act({ do: 'up' })} disabled={level === 'context'} title="One level up (say “go up”)">↑</button>
      <ol className="fb-levels" aria-label="C4 levels">
        {LEVELS.map((l) => {
          const delegated = feature.delegated.includes(l);
          return (
            <li key={l} className={`${l === level ? 'here' : ''}${delegated ? ' agents' : ''}`} aria-current={l === level ? 'step' : undefined}>
              <span className="lv">
                {l}
                {at(l) > 0 && <span className="n" title={`${at(l)} accepted decision(s)`}>{at(l)}</span>}
              </span>
              <Toggle.Root
                className="deleg"
                title={delegated ? 'Agents work this level out. Click to take it back.' : 'Hand this level to agents'}
                pressed={delegated}
                onPressedChange={(on) => act({ do: on ? 'delegate' : 'takeback', levels: [l] })}
              >
                {delegated ? 'agents' : 'people'}
              </Toggle.Root>
            </li>
          );
        })}
      </ol>
      <button className="btn small" onClick={() => act({ do: 'down' })} disabled={level === 'code'} title="One level down (say “go down”)">↓</button>
      </div>
      <div className="fb-who" aria-label={`Taking part at the ${level} level`}>
        {who.map((w) => {
          const a = agentName.get(w);
          return (
            <span key={w} className={`chip${a ? ' agent' : ''}${running.has(w) ? ' busy' : ''}`} title={a?.agent.role ?? 'person'}>
              {a?.agent.name ?? w}
              <button aria-label={`Remove ${w}`} onClick={() => act({ do: 'participants', level, remove: [w] })}>×</button>
            </span>
          );
        })}
        <Select
          label="Add a participant at this level"
          value=""
          placeholder="+ agent"
          options={candidates.map((a) => ({ value: a.agent.id, label: a.agent.name }))}
          onChange={(id: string) => act({ do: 'participants', level, add: [id] })}
        />
      </div>
      <Decided decisions={mine.filter((d) => d.status === "accepted")} level={feature.level} />
      {meeting}
      {reviewing && <span className="fb-review">Reviewing {String(reviewing).padStart(4, '0')}</span>}
      {thinking && <span className="thinking">thinking…</span>}
    </div>
  );
}

/** What the bellboy found still needs the people, at this level first. */
function OpenPoints({ feature, level }: { feature: Feature; level: Level }) {
  const here = feature.open?.[level] ?? [];
  const elsewhere = LEVELS.filter((l) => l !== level && (feature.open?.[l]?.length ?? 0) > 0);
  if (here.length === 0 && elsewhere.length === 0) return null;
  return (
    <div className="open-points" aria-live="polite">
      {here.length > 0 && (
        <>
          <b>Needs your decision at the {level} level</b>
          <ol>
            {here.map((q) => (
              <li key={q}>{q}</li>
            ))}
          </ol>
        </>
      )}
      {elsewhere.map((l) => (
        <div key={l} className="open-elsewhere">
          Still open at the {l} level: {feature.open?.[l]?.length}
        </div>
      ))}
    </div>
  );
}

/** The Contract section of a decision: what it fixes that others build on. */
export function contractOf(body: string): string {
  return body.split('## Contract\n')[1]?.split('\n## ')[0].trim() ?? '';
}

/** What the feature decided so far, level by level, with the agreed contracts. */
function Decided({ decisions, level }: { decisions: Decision[]; level: Level }) {
  if (decisions.length === 0) return <p className="decided-none">Nothing decided yet for this feature.</p>;
  return (
    // Keyed by level: arriving at a level opens what was decided there.
    <Accordion.Root key={level} type="multiple" defaultValue={[level]} className="decided" aria-label="Decided so far">
      {LEVELS.filter((l) => decisions.some((d) => d.level === l)).map((l) => {
        const ds = decisions.filter((d) => d.level === l);
        return (
          <Accordion.Item key={l} value={l} className="decided-level">
            <Accordion.Header asChild>
              <div>
                <Accordion.Trigger className="decided-head">
                  <Caret /> Decided at the {l} level <span className="n">{ds.length}</span>
                </Accordion.Trigger>
              </div>
            </Accordion.Header>
            <Accordion.Content>
            {ds.map((d) => {
              const contract = contractOf(d.body);
              return (
                <div key={d.number} className="decided-item">
                  <div>
                    <span className="num">{String(d.number).padStart(4, '0')}</span> {d.title}
                    <button className="deleg" title="Look at this decision again (say “review decision N”)" onClick={() => act({ do: 'review', decision: d.number })}>
                      Review
                    </button>
                  </div>
                  {contract ? <pre className="contract" title="Agreed contract">{contract}</pre> : <span className="no-contract">No contract</span>}
                </div>
              );
            })}
            </Accordion.Content>
          </Accordion.Item>
        );
      })}
    </Accordion.Root>
  );
}

/** The code level: the open feature's code diff. Refreshed while the Implementer works. */
export function CodeSpecs({ component, model }: { component: string; decisions?: Decision[]; model: Model | null }) {
  const [d, setD] = useState<{ from: string; diff: string } | null>(null);
  useEffect(() => {
    const load = () => fetch('/api/code/diff').then((r) => r.json()).then(setD).catch(() => {});
    load();
    const t = setInterval(load, 10000);
    return () => clearInterval(t);
  }, []);
  const name = model?.elements.find((e) => e.id === component)?.name ?? component;
  const files = (d?.diff ?? '').split(/^(?=diff --git )/m).filter((f) => f.trim());
  return (
    <div className="code-specs">
      <div className="cs-head">
        Code of <b>{name}</b> <span className="status">{d ? `${files.length} files, ${d.from}` : 'loading…'}</span>
      </div>
      {d && files.length === 0 && <div className="empty-hint">No code yet. Say “build it”.</div>}
      {files.map((f) => {
        const lines = f.split('\n');
        const path = lines[0].replace(/^diff --git a\/(\S+) .*/, '$1');
        const body = lines.slice(1).filter((l) => !/^(index |--- |\+\+\+ |new file|deleted file|similarity|rename )/.test(l));
        return (
          <details key={path} open className="cs-file">
            <summary>{path}</summary>
            <pre>
              {body.map((l, k) => (
                <div key={k} className={l.startsWith('+') ? 'add' : l.startsWith('-') ? 'del' : l.startsWith('@@') ? 'hunk' : ''}>
                  {l || ' '}
                </div>
              ))}
            </pre>
          </details>
        );
      })}
    </div>
  );
}
