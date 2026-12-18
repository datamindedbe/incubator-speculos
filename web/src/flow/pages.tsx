// The Specs page (one spec per feature per floor) and the Rules page (the ADRs).
import { useState } from 'react';
import type { Decision, DecisionStatus, Level } from '../types';
import { go, type Live } from './FlowApp';
import { DecisionDetail, SpecSections } from './edit';
import { Md } from './md';
import { FLOOR_COLOR, FLOOR_NAME, floorInfo, floorsOf, isAdr, num } from './util';

export function SpecsPage({ live, sel }: { live: Live; sel?: string }) {
  const floors = floorsOf(live.settings);
  const features = [...live.features].sort((a, b) => b.number - a.number);
  const [fn, fl] = (sel ?? '').split('.');
  const cur = features.find((f) => String(f.number) === fn) ?? features[0];
  const level = (floors.includes(fl as Level) ? fl : cur?.level && floors.includes(cur.level) ? cur.level : floors[0]) as Level;
  const info = cur ? floorInfo(cur, level) : undefined;
  const reached = (l: Level) => !!cur && (cur.status === 'done' || floors.indexOf(l) <= floors.indexOf(cur.level));
  return (
    <div className="fw-wrap">
      <div className="fw-big">Specs</div>
      <div className="fw-muted fw-intro">One spec per feature per floor, with fixed sections. Each goes down once its gate is green.</div>
      {!cur ? (
        <div className="fw-card fw-pane fw-muted">No features yet.</div>
      ) : (
        <div className="fw-split">
          <div className="fw-card fw-list">
            {features.map((f) => (
              <div key={f.number}>
                <div className={`fw-grp${f.number === cur.number ? ' cur' : ''}`} onClick={() => go(`specs/${f.number}`)}>
                  {num(f.number)} {f.title}
                </div>
                {f.number === cur.number &&
                  floors.map((l) => {
                    const n = floorInfo(f, l)?.sections.reduce((a, [, i]) => a + i.length, 0) ?? 0;
                    return (
                      <div key={l} className={`fw-lrow${l === level ? ' cur' : ''}`} onClick={() => go(`specs/${f.number}.${l}`)}>
                        <span className="fw-ico" style={{ color: FLOOR_COLOR[l] }}>
                          ↓
                        </span>
                        <span className="fw-xx">
                          {FLOOR_NAME[l]}
                          <small>{floorInfo(f, l)?.spec}</small>
                        </span>
                        <span className="fw-tag">{n ? `${n} items` : 'empty'}</span>
                      </div>
                    );
                  })}
              </div>
            ))}
          </div>
          <div className="fw-card fw-pane">
            {info ? (
              <>
                <div className="fw-fhead">
                  <b>
                    {num(cur.number)} · {FLOOR_NAME[level]}
                  </b>
                  <span className="fw-tag">{info.spec}</span>
                  <span className={`fw-tag ${info.gate.length && info.gate.every((g) => g.ok) ? 'fw-ok' : reached(level) ? 'fw-warn' : ''}`}>
                    gate {info.gate.filter((g) => g.ok).length}/{info.gate.length}
                  </span>
                  <span className="fw-sp" />
                  <a className="fw-link" href={`#/f/${cur.number}`}>
                    open the session
                  </a>
                </div>
                <div className="fw-muted fw-small fw-mb">
                  <code>features/{cur.file.replace(/\.md$/, '')}/</code>
                </div>
                <div className="fw-spec">
                  <h1>
                    {FLOOR_NAME[level]} · {cur.title}
                  </h1>
                  {level === floors[0] && cur.why && <Md className="fw-lead" text={cur.why} />}
                  <SpecSections f={cur} level={level} editable={cur.status === 'open'} />
                </div>
              </>
            ) : (
              <div className="fw-muted">No spec for this floor.</div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

const STATUS_ORDER: DecisionStatus[] = ['proposed', 'accepted', 'implementing', 'implemented', 'superseded', 'rejected'];
const STATUS_TAG: Record<DecisionStatus, string> = {
  proposed: 'fw-warn',
  accepted: 'fw-ok',
  implementing: 'fw-acc',
  implemented: 'fw-ok',
  superseded: '',
  rejected: 'fw-bad',
};

export function RulesPage({ live, sel }: { live: Live; sel?: string }) {
  const [editing, setEditing] = useState(false);
  const ds = live.decisions.filter(isAdr).sort((a, b) => b.number - a.number);
  const cur: Decision | undefined = ds.find((d) => String(d.number) === sel) ?? ds[0];
  const feature = (n?: number) => live.features.find((f) => f.number === n);
  return (
    <div className="fw-wrap">
      <div className="fw-big">Rules</div>
      <div className="fw-muted fw-intro">The house rules (ADRs). The moderator applies the accepted ones in every session. A feature's own decisions (DRs) live with the feature; promote one when it binds other features too.</div>
      {!cur ? (
        <div className="fw-card fw-pane fw-muted">No ADRs yet. Promote a feature decision to make it a house rule.</div>
      ) : (
        <div className="fw-split">
          <div className="fw-card fw-list">
            {STATUS_ORDER.map((s) => {
              const xs = ds.filter((d) => d.status === s);
              if (!xs.length) return null;
              return (
                <div key={s}>
                  <div className="fw-grp">
                    {s} · {xs.length}
                  </div>
                  {xs.map((d) => (
                    <div key={d.number} className={`fw-lrow${d === cur ? ' cur' : ''}`} onClick={() => go(`rules/${d.number}`)}>
                      <span className="fw-ico">§</span>
                      <span className="fw-xx">
                        ADR-{d.number} {d.title}
                        <small>
                          {d.feature ? `${num(d.feature)}${d.level ? ` · ${FLOOR_NAME[d.level]}` : ''}` : 'system-wide'} · {d.date}
                        </small>
                      </span>
                    </div>
                  ))}
                </div>
              );
            })}
          </div>
          <div className="fw-card fw-pane">
            {editing && <DecisionDetail d={cur} onClose={() => setEditing(false)} />}
            <div className="fw-fhead">
              <b>
                ADR-{cur.number} {cur.title}
              </b>
              <span className={`fw-tag ${STATUS_TAG[cur.status]}`}>{cur.status}</span>
              <span className="fw-sp" />
              <span className="fw-muted fw-small">{cur.date}</span>
              <button className="fw-quietlink" onClick={() => setEditing(true)}>
                Edit
              </button>
            </div>
            <div className="fw-muted fw-small fw-mb">
              {cur.feature ? (
                <>
                  Promoted from{' '}
                  <a className="fw-link" href={`#/f/${cur.feature}/details`}>
                    {num(cur.feature)} {feature(cur.feature)?.title ?? ''}
                  </a>
                </>
              ) : (
                'System-wide'
              )}
              {cur.deciders.length > 0 && ` · decided by ${cur.deciders.join(', ')}`}
              {cur.supersedes?.length ? ` · supersedes ${cur.supersedes.map((n) => `ADR-${n}`).join(', ')}` : ''}
            </div>
            <Md className="fw-adr" text={cur.body.replace(/^#\s.*\n/, '')} />
          </div>
        </div>
      )}
    </div>
  );
}
