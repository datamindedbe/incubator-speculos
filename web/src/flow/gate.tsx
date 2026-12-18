// The gate before riding down, and a proposal to send the feature back.
import { useState } from 'react';
import { api, report } from '../api';
import type { Feature, FloorInfo, Level, ModeratorStyle } from '../types';
import { Icon, ModFace } from './faces';
import { FLOOR_COLOR, FLOOR_NAME, needOf, num } from './util';

export function GateSheet({ f, fl, floors, isRoom, onClose, onDiff }: { f: Feature; fl: FloorInfo; floors: Level[]; isRoom: boolean; onClose: () => void; onDiff?: () => void }) {
  const [override, setOverride] = useState(false);
  const [reason, setReason] = useState('');
  const next = floors[floors.indexOf(fl.level) + 1];
  const ok = fl.gate.filter((g) => g.ok).length;
  const green = fl.gate.length > 0 && ok === fl.gate.length;
  const filled = fl.sections.filter(([, items]) => items.length);
  const ride = (why?: string) => api.act(why ? { do: 'gate', override: why } : { do: 'gate' }).then(onClose, report);
  return (
    <div className="fw-scrim" onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div className="fw-card fw-sheet" role="dialog" aria-label="Gate">
        <div className="fw-gtop">
          <span className="fw-fchip" style={{ ['--c' as string]: FLOOR_COLOR[fl.level] }}>{FLOOR_NAME[fl.level]}</span>
          <span className="fw-muted">→</span>
          {next ? <span className="fw-fchip" style={{ ['--c' as string]: FLOOR_COLOR[next] }}>{FLOOR_NAME[next]}</span> : <span className="fw-fchip">done</span>}
          <span className="fw-sp" />
          <span className="fw-muted fw-small">
            Gate · {num(f.number)} {f.title}
          </span>
          {onDiff && (
            <button className="fw-quietlink" onClick={onDiff}>
              Diff
            </button>
          )}
        </div>
        <h3>{green ? (next ? 'Ready to ride down' : 'Ready to complete') : 'Not ready yet'}</h3>
        {!next && <p className="fw-muted">This is the last floor: nothing is below it. Passing its gate completes the feature.</p>}
        <div className="fw-gprog">
          <span>
            {ok} of {fl.gate.length} ready
          </span>
        </div>
        <div className="fw-prog big">
          <i style={{ width: `${fl.gate.length ? (ok / fl.gate.length) * 100 : 0}%` }} />
        </div>
        <div className="fw-checks">
          {fl.gate.map((g) => (
            <div key={g.what} className={`fw-crow${g.ok ? ' ok' : ''}`}>
              <span className="fw-tick">{g.ok ? <Icon name="check" size={14} /> : ''}</span>
              {g.ok ? needOf(g.what).text.split(":")[0] : (g.needed ?? needOf(g.what).text)}
            </div>
          ))}
        </div>
        <details className="fw-gdiff">
          <summary>
            What goes down · {fl.spec} · {filled.length} of {fl.sections.length} sections filled
          </summary>
          <div className="fw-diff">
            {fl.sections.map(([name, items]) => (
              <div key={name}>
                <b>{name}</b>
                {items.length ? items.map((i) => <div key={i} className="fw-add">+ {i}</div>) : <div className="fw-muted">empty</div>}
              </div>
            ))}
          </div>
        </details>
        {override && (
          <form
            className="fw-ovr"
            onSubmit={(e) => {
              e.preventDefault();
              if (reason.trim()) ride(reason.trim());
            }}
          >
            <input className="fw-input" autoFocus placeholder={next ? 'Why go down anyway? It is kept with the feature.' : 'Why complete it anyway? It is kept with the feature.'} value={reason} onChange={(e) => setReason(e.target.value)} />
            <button className="fw-btn" disabled={!reason.trim() || !isRoom}>
              {next ? 'Go down anyway' : 'Complete anyway'}
            </button>
          </form>
        )}
        <div className="fw-acts">
          <button className="fw-btn fw-ghost" onClick={onClose}>
            Back
          </button>
          {!green && !override && (
            <button className="fw-link fw-quietlink" onClick={() => setOverride(true)}>
              Override…
            </button>
          )}
          <span className="fw-sp" />
          {next ? (
            <button className="fw-btn fw-primary" disabled={!green || !isRoom} onClick={() => ride()}>
              Approve and ride down ↓
            </button>
          ) : (
            <>
              <button className="fw-btn" disabled={!green || !isRoom} onClick={() => api.act({ do: 'implement' }).then(onClose, report)} title="Let the Implementer build what the specs say">
                Build with the Implementer
              </button>
              <button className="fw-btn fw-primary" disabled={!green || !isRoom} onClick={() => ride()}>
                Complete the feature ✓
              </button>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

export function SendBackBar({ f, floors, style }: { f: Feature; floors: Level[]; style: ModeratorStyle }) {
  const back = f.sendBack!;
  const [pick, setPick] = useState<Level | ''>('');
  return (
    <div className="fw-banner inv">
      <ModFace style={style} small />
      <span className="fw-sp">
        <b>{back.proposedBy}</b> proposes going back to <b>{FLOOR_NAME[back.floor]}</b>
        {back.reason ? `: ${back.reason}` : '.'}
      </span>
      <select className="fw-select" value={pick} onChange={(e) => setPick(e.target.value as Level)} aria-label="Another floor">
        <option value="">another floor…</option>
        {floors
          .filter((l) => l !== back.floor)
          .map((l) => (
            <option key={l} value={l}>
              {FLOOR_NAME[l]}
            </option>
          ))}
      </select>
      <button className="fw-btn fw-ghost" onClick={() => api.act({ do: 'sendback.dismiss' }).catch(report)}>
        Stay
      </button>
      <button className="fw-btn fw-primary" onClick={() => api.act(pick ? { do: 'sendback.confirm', floor: pick } : { do: 'sendback.confirm' }).then(() => setPick(''), report)}>
        {pick ? `Go to ${FLOOR_NAME[pick]}` : `Back to ${FLOOR_NAME[back.floor]} ↑`}
      </button>
    </div>
  );
}
