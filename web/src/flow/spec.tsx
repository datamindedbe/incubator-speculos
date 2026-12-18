// A spec as a readable page: the requirements first, each marked passed, failed
// or not run; opening one shows its scenarios. People change a spec by telling
// the agent or by editing its files.
import { useState } from 'react';
import type { Outcome, SpecReport } from '../types';
import { FileEditor } from './edit';
import { Md } from './md';

const OUTCOME: Record<Outcome, { label: string; tag: string }> = {
  passed: { label: 'Passed', tag: 'fw-ok' },
  failed: { label: 'Failed', tag: 'fw-bad' },
  'not-run': { label: 'Not run', tag: '' },
};

export const OutcomeTag = ({ outcome }: { outcome: Outcome }) => <span className={`fw-tag ${OUTCOME[outcome].tag}`}>{OUTCOME[outcome].label}</span>;

/** One line about a spec: what is wrong first, else how many requirements passed. */
export function specState(s: SpecReport): { text: string; tag: string } {
  const of = s.requirements.length;
  const n = (o: Outcome) => s.requirements.filter((r) => r.outcome === o).length;
  if (n('failed')) return { text: `${n('failed')} failed`, tag: 'fw-bad' };
  if (s.errors.length) return { text: 'not complete', tag: 'fw-warn' };
  return n('passed') === of ? { text: `${of} passed`, tag: 'fw-ok' } : { text: `${n('passed')} of ${of} passed`, tag: '' };
}

/** `feature` is the open feature the spec is a draft of; without it the page is read-only. */
export function SpecView({ spec, feature }: { spec: SpecReport; feature?: number }) {
  const [editing, setEditing] = useState<string | null>(null);
  return (
    <div className="fw-spec">
      <h1>{spec.title || spec.id}</h1>
      {feature !== undefined && <p className="fw-form">Each requirement: one sentence with one "must". Each scenario: Given, When, Then.</p>}
      <ul className="fw-reqs" aria-label="Requirements">
        {spec.requirements.map((r) => (
          <li key={r.id}>
            <details>
              <summary>
                <b>{r.id}</b>
                <span className="fw-xx">{r.text}</span>
                <OutcomeTag outcome={r.outcome} />
              </summary>
              {r.scenarios.length ? (
                r.scenarios.map((s) => (
                  <div key={s.name} className="fw-scenario">
                    <div className="fw-fhead">
                      <b>{s.name}</b>
                      <OutcomeTag outcome={s.outcome} />
                    </div>
                    {s.steps.map((step, i) => (
                      <div key={i}>{step}</div>
                    ))}
                  </div>
                ))
              ) : (
                <p className="fw-muted">No scenario yet.</p>
              )}
            </details>
          </li>
        ))}
      </ul>
      {!spec.requirements.length && <p className="fw-muted">No requirements yet.</p>}
      {spec.errors.length > 0 && (
        <>
          <h2>Still to fix</h2>
          <ul className="fw-bad">
            {spec.errors.map((e) => (
              <li key={e}>{e}</li>
            ))}
          </ul>
        </>
      )}
      <h2>Why</h2>
      {spec.why ? <Md text={spec.why} /> : <p className="fw-muted">Not written yet.</p>}
      <p className="fw-muted">Owner: {spec.owner || 'nobody yet'}</p>
      {feature !== undefined && (
        <p>
          <button className="fw-link" onClick={() => setEditing('spec.yaml')}>
            Edit requirements
          </button>{' '}
          <button className="fw-link" onClick={() => setEditing('scenarios.feature')}>
            Edit scenarios
          </button>
        </p>
      )}
      {editing && feature !== undefined && <FileEditor feature={feature} path={`specs/${spec.id}/${editing}`} onClose={() => setEditing(null)} />}
    </div>
  );
}
