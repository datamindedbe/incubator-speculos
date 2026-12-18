// Home: the feature cards with four floor lamps and who is in. A card opens in
// place; the other features fold into a narrow rail on the left.
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { api, report } from '../api';
import type { Feature, Level, Spend } from '../types';
import { Face, Icon, Lamps } from './faces';
import { go, type Live, type Sub } from './FlowApp';
import { Details } from './more';
import { Session } from './session';
import { eur, FLOOR_NAME, floorHistory, floorsOf, intentOf, isAdr, lampsOf, myName, num, peopleIn, totalSpend, whyLine } from './util';

export function Who({ f, max = 4 }: { f: Feature; max?: number }) {
  const ppl = peopleIn(f).filter((p) => p.state !== 'not').slice(0, max);
  const me = myName();
  return (
    <span className="fw-who">
      {ppl.map((p) => (
        <Face key={p.name} name={p.name} state={p.state} small me={p.name === me} />
      ))}
    </span>
  );
}

function RailItem({ f, live, wide, onOpen }: { f: Feature; live: Live; wide: boolean; onOpen: () => void }) {
  const floors = floorsOf(live.settings);
  return (
    <button className="fw-railitem" data-card={f.number} onClick={onOpen} title={`${num(f.number)} ${f.title}`}>
      <span className="fw-railname">{wide ? `${num(f.number)} ${f.title}` : num(f.number)}</span>
      <Lamps lamps={lampsOf(f, floors)} floors={floors} small />
      {wide && <span className={`fw-railwhy${whyLine(f).waits ? ' w' : ''}`}>{whyLine(f).text}</span>}
    </button>
  );
}

function NewFeature({ onClose }: { onClose: () => void }) {
  const [mode, setMode] = useState<'describe' | 'title'>('describe');
  const [title, setTitle] = useState('');
  const [why, setWhy] = useState('');
  const [busy, setBusy] = useState(false);
  const submit = () => {
    let t = title.trim();
    let w = why.trim();
    if (mode === 'describe') {
      // The first sentence names it; the whole text is the why.
      w = why.trim();
      t = w.split(/[.!?\n]/)[0].trim().slice(0, 70);
    }
    if (!t || !w) return;
    setBusy(true);
    api.act({ do: 'feature', title: t, why: w }).then(onClose, (e) => (setBusy(false), report(e)));
  };
  return (
    <form
      className="fw-card fw-new"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <div className="fw-seg">
        <button type="button" className={mode === 'describe' ? 'cur' : ''} onClick={() => setMode('describe')}>
          Describe it
        </button>
        <button type="button" className={mode === 'title' ? 'cur' : ''} onClick={() => setMode('title')}>
          Title and why
        </button>
      </div>
      {mode === 'title' && <input autoFocus className="fw-input" placeholder="Title, e.g. Ping owners of stale assets" value={title} onChange={(e) => setTitle(e.target.value)} />}
      <textarea
        autoFocus={mode === 'describe'}
        className="fw-input"
        rows={3}
        placeholder={mode === 'describe' ? 'Say the problem, and who has it. The Idea agent asks what it needs.' : 'Why: the problem, and who has it'}
        value={why}
        onChange={(e) => setWhy(e.target.value)}
      />
      <div className="fw-acts">
        <span className="fw-muted">One flow, floor by floor</span>
        <span className="fw-sp" />
        <button type="button" className="fw-btn fw-ghost" onClick={onClose}>
          Cancel
        </button>
        <button className="fw-btn fw-primary" disabled={busy || !why.trim() || (mode === 'title' && !title.trim())}>
          Start on the Idea floor
        </button>
      </div>
    </form>
  );
}

/** Animate cards from where they were to where they are (FLIP). */
function useFlip(dep: unknown) {
  const before = useRef<Map<string, DOMRect>>(new Map());
  const capture = () => {
    before.current = new Map([...document.querySelectorAll<HTMLElement>('[data-card]')].map((e) => [e.dataset.card!, e.getBoundingClientRect()]));
  };
  useLayoutEffect(() => {
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    document.querySelectorAll<HTMLElement>('[data-card]').forEach((e) => {
      const a = before.current.get(e.dataset.card!);
      if (!a || !e.animate) return;
      const b = e.getBoundingClientRect();
      if (Math.abs(a.left - b.left) < 1 && Math.abs(a.top - b.top) < 1 && Math.abs(a.width - b.width) < 1) return;
      e.animate(
        [
          { transformOrigin: 'top left', transform: `translate(${a.left - b.left}px,${a.top - b.top}px) scale(${a.width / b.width},${Math.min(a.height / b.height, 4)})` },
          { transformOrigin: 'top left', transform: 'none' },
        ],
        { duration: 380, easing: 'cubic-bezier(.2,.8,.2,1)' },
      );
    });
    before.current = new Map();
  }, [dep]);
  return capture;
}

export function Home({ live, open, sub, at }: { live: Live; open: number | null; sub: Sub; at?: Level }) {
  const [adding, setAdding] = useState(false);
  const [wide, setWide] = useState(() => localStorage.getItem('flow.rail') !== 'narrow');
  const capture = useFlip(open);
  const openIt = (n: number | null) => {
    capture();
    go(n === null ? '' : `f/${n}`);
  };
  const features = [...live.features].sort((a, b) => (a.status === b.status ? b.number - a.number : a.status === 'open' ? -1 : 1));
  const big = open !== null ? features.find((f) => f.number === open) : undefined;
  const floors = floorsOf(live.settings);

  if (big) {
    const toggle = () => {
      localStorage.setItem('flow.rail', wide ? 'narrow' : 'wide');
      setWide(!wide);
    };
    return (
      <div className={`fw-opened${wide ? '' : ' narrow'}`}>
        <nav className="fw-rail" aria-label="Features">
          <div className="fw-railhead">
            <button className="fw-iconbtn" onClick={() => openIt(null)} title="All features" aria-label="All features">
              <Icon name="left" />
            </button>
            {wide && <span className="fw-label">Features</span>}
            <span className="fw-sp" />
            <button className="fw-iconbtn" onClick={toggle} title={wide ? 'Narrow' : 'Wider'} aria-label={wide ? 'Narrow the list' : 'Widen the list'}>
              <Icon name={wide ? 'left' : 'right'} size={14} />
            </button>
          </div>
          {features.map((f) => (
            <div key={f.number} className={f.number === big.number ? 'fw-railcur' : ''}>
              <RailItem f={f} live={live} wide={wide} onOpen={() => openIt(f.number)} />
            </div>
          ))}
          <button className="fw-railitem fw-railnew" onClick={() => (go(''), setTimeout(() => setAdding(true)))} title="New feature">
            <Icon name="plus" size={14} /> {wide && 'New feature'}
          </button>
        </nav>
        <div className="fw-card fw-fc big" data-card={big.number}>
          {sub === 'session' ? <Session f={big} live={live} at={at} onClose={() => openIt(null)} /> : <Details f={big} live={live} focus={sub === 'monitor' ? 'monitor' : undefined} />}
        </div>
      </div>
    );
  }

  return (
    <div className="fw-wrap fw-landing">
      <section className="fw-flist">
        <div className="fw-flisthead">
          <div className="fw-big">Features</div>
          {features.some((f) => f.spend) && <HomeSpend features={features} />}
          <span className="fw-sp" />
          {!adding && (
            <button className="fw-btn fw-primary" onClick={() => setAdding(true)}>
              <Icon name="plus" size={15} /> New feature
            </button>
          )}
        </div>
        {adding && <NewFeature onClose={() => setAdding(false)} />}
        {features.length === 0 && <div className="fw-muted fw-empty">No features yet. Start one: say the problem, the Idea agent drafts the rest.</div>}
        <ul className="fw-rows">
          {features.map((f) => (
            <FeatureRow key={f.number} f={f} live={live} floors={floors} onOpen={() => openIt(f.number)} />
          ))}
        </ul>
      </section>
      <RulesColumn live={live} />
    </div>
  );
}

/** How many house rules a feature breaks now: the server sends a count or a list. */
export function violationsOf(f: Feature): number {
  const v = (f as Feature & { violations?: number | unknown[] }).violations;
  return Array.isArray(v) ? v.length : typeof v === 'number' ? v : 0;
}

function FeatureRow({ f, live, floors, onOpen }: { f: Feature; live: Live; floors: Level[]; onOpen: () => void }) {
  const lamps = lampsOf(f, floors);
  const back = new Set<Level>(floorHistory(f, live.transcript).filter((p) => p.back).map((p) => p.level));
  if (f.sendBack) back.add(f.sendBack.floor);
  const why = whyLine(f);
  const v = violationsOf(f);
  return (
    <li className="fw-frow" data-card={f.number}>
      <button className="fw-frowmain fw-plainbtn" onClick={onOpen}>
        <span className="fw-frowtitle">
          <span className="fw-muted">{num(f.number)}</span> {f.title}
          {v > 0 && (
            <span className="fw-vbadge" title={`${v} house rule${v === 1 ? '' : 's'} broken`}>
              {v} {v === 1 ? 'rule' : 'rules'}
            </span>
          )}
        </span>
        <span className="fw-frowintent">{intentOf(f)}</span>
        <span className="fw-frowwho">
          <Who f={f} />
          <span className={why.waits ? 'fw-warntext' : 'fw-muted'}>{why.text}</span>
        </span>
      </button>
      <div className="fw-frowside">
        <div className="fw-elevator" role="group" aria-label={`Floors of ${num(f.number)}`}>
          {floors.map((l, i) => (
            <button
              key={l}
              className={`fw-ebtn ${lamps[i]}${f.status === 'done' ? ' done' : ''}`}
              onClick={() => go(`f/${f.number}/at/${l}`)}
              title={`${FLOOR_NAME[l]}: ${lamps[i] === 'on' ? 'passed' : lamps[i] === 'off' ? 'ahead' : 'here now'}${back.has(l) ? ' · sent back here' : ''}`}
            >
              {FLOOR_NAME[l]}
              {back.has(l) && <i className="fw-ebback" />}
            </button>
          ))}
        </div>
        {f.spend && <SpendLine s={f.spend} />}
      </div>
    </li>
  );
}

/** A feature's spend: one total, a thin bar people vs agents, and the split. */
export function SpendLine({ s }: { s: Spend }) {
  if (s.total <= 0) return <div className="fw-spend fw-muted">Nothing spent yet</div>;
  const share = s.total > 0 ? (s.people / s.total) * 100 : 0;
  return (
    <div className="fw-spend" title={`Spent so far: people for their time in the room, agents for their tokens${s.estimated ? '; some agent costs are estimated' : ''}`}>
      <div className="fw-spendtop">
        <b>{eur(s.total, s.estimated)}</b>
        <span className="fw-muted">spent</span>
      </div>
      <div className="fw-spendbar" aria-hidden="true">
        {s.total > 0 && (
          <>
            <i className="p" style={{ width: `${share}%` }} />
            <i className="a" style={{ width: `${100 - share}%` }} />
          </>
        )}
      </div>
      <div className="fw-spendsplit">
        <span className="p">people {eur(s.people)}</span>
        <span className="fw-muted"> · </span>
        <span className="a">agents {eur(s.agents, s.estimated)}</span>
      </div>
    </div>
  );
}

function HomeSpend({ features }: { features: Feature[] }) {
  const t = totalSpend(features);
  return (
    <span className="fw-homespend" title={`people ${eur(t.people)} · agents ${eur(t.agents, t.estimated)}`}>
      <span className="fw-muted">spent so far</span> {eur(t.total, t.estimated)}
    </span>
  );
}

type Rule = { adr: number; title: string; scope?: string; status: string; violations: { feature: number; floor?: Level; why: string; since?: string }[] };

function RulesColumn({ live }: { live: Live }) {
  const [server, setServer] = useState<Rule[] | null>(null);
  useEffect(() => {
    let off = false;
    fetch('/api/rules')
      .then((r) => (r.ok ? r.json() : null))
      .then((j) => !off && setServer(Array.isArray(j) ? j : null))
      .catch(() => !off && setServer(null));
    return () => {
      off = true;
    };
  }, [live.decisions, live.features]);
  const rules: Rule[] =
    server ??
    live.decisions
      .filter(isAdr)
      .filter((d) => d.status !== 'rejected' && d.status !== 'superseded')
      .sort((a, b) => b.number - a.number)
      .map((d) => ({ adr: d.number, title: d.title, status: d.status, violations: [] }));
  const broken = rules.reduce((a, r) => a + (r.violations?.length ?? 0), 0);
  return (
    <aside className="fw-rulescol">
      <div className="fw-flisthead">
        <h3>Rules</h3>
        <span className="fw-muted fw-small">{broken ? `${broken} broken` : 'none broken'}</span>
        <span className="fw-sp" />
        <a className="fw-quietlink" href="#/rules">
          All
        </a>
      </div>
      {rules.length === 0 && <p className="fw-muted">No house rules yet. Promote a decision to make one.</p>}
      <ul className="fw-rulelist">
        {rules.map((r) => (
          <li key={r.adr} className={r.violations?.length ? 'broken' : ''}>
            <a className="fw-rulehead" href={`#/rules/${r.adr}`}>
              <span className="fw-adrlabel">ADR {r.adr}</span>
              <span className="fw-xx">{r.title}</span>
              <span className="fw-muted fw-small">{r.status}</span>
            </a>
            {(r.violations ?? []).map((v, i) => (
              <a key={i} className="fw-violation" href={`#/f/${v.feature}${v.floor ? `/at/${v.floor}` : ''}`}>
                <Icon name="shield" size={14} />
                <span>
                  <b>{num(v.feature)}</b>
                  {v.floor ? ` · ${FLOOR_NAME[v.floor]}` : ''} · {v.why}
                </span>
              </a>
            ))}
          </li>
        ))}
      </ul>
    </aside>
  );
}
