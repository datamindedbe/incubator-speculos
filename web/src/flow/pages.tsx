// The Specs page (one spec per capability) and the Rules page (the ADRs).
import { useEffect, useState } from 'react';
import { api, report } from '../api';
import type { Decision, DecisionStatus, Feature, SpecReport } from '../types';
import { go, type Live } from './FlowApp';
import { DecisionDetail } from './edit';
import { Md } from './md';
import { SpecView, specState } from './spec';
import { FLOOR_NAME, isAdr, num } from './util';

/** The product's specs, and the drafts of the open features. `sel` is `<spec>` or `<feature>.<spec>`. */
export function SpecsPage({ live, sel = '' }: { live: Live; sel?: string }) {
  const [product, setProduct] = useState<SpecReport[]>([]);
  useEffect(() => {
    api.specs().then(setProduct, report);
  }, []);
  const groups = [
    { name: 'The product', feature: undefined as Feature | undefined, specs: product },
    ...live.features
      .filter((f) => f.status === 'open')
      .sort((a, b) => b.number - a.number)
      .map((f) => ({ name: `${num(f.number)} ${f.title}`, feature: f as Feature | undefined, specs: f.specs ?? [] })),
  ].filter((g) => g.specs.length);
  const all = groups.flatMap((g) => g.specs.map((spec) => ({ spec, feature: g.feature, key: g.feature ? `${g.feature.number}.${spec.id}` : spec.id })));
  const cur = all.find((x) => x.key === sel) ?? all.find((x) => String(x.feature?.number) === sel) ?? all[0];
  return (
    <div className="fw-wrap">
      <div className="fw-big">Specs</div>
      <div className="fw-muted fw-intro">One spec per capability. A feature changes its own copy, which becomes the product's spec when the feature merges.</div>
      {!cur ? (
        <div className="fw-card fw-pane fw-muted">No specs yet. A new feature starts with one.</div>
      ) : (
        <div className="fw-split">
          <div className="fw-card fw-list">
            {groups.map((g) => (
              <div key={g.name}>
                <div className="fw-grp">{g.name}</div>
                {all
                  .filter((x) => x.feature === g.feature)
                  .map(({ key, spec }) => {
                    const state = specState(spec);
                    return (
                      <div key={key} className={`fw-lrow${key === cur.key ? ' cur' : ''}`} onClick={() => go(`specs/${key}`)}>
                        <span className="fw-xx">{spec.title || spec.id}</span>
                        <span className={`fw-tag ${state.tag}`}>{state.text}</span>
                      </div>
                    );
                  })}
              </div>
            ))}
          </div>
          <div className="fw-card fw-pane">
            <SpecView key={cur.key} spec={cur.spec} feature={cur.feature?.number} />
            {cur.feature && (
              <a className="fw-link" href={`#/f/${cur.feature.number}`}>
                Open the session
              </a>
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
