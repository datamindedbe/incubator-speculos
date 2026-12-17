import { useState } from 'react';
import { api, report } from './api';
import type { Decision, DecisionStatus, Model } from './types';

const NEXT: DecisionStatus[] = ['accepted', 'implementing', 'implemented', 'superseded', 'rejected'];

/** `**bold**` and `code` inside a line. */
function Inline({ text }: { text: string }) {
  return (
    <>
      {text.split(/(\*\*[^*]+\*\*|`[^`]+`)/).map((part, i) =>
        part.startsWith('**') ? <b key={i}>{part.slice(2, -2)}</b> : part.startsWith('`') ? <code key={i}>{part.slice(1, -1)}</code> : part,
      )}
    </>
  );
}

/** Light Markdown: headings, quotes and list items; the rest as paragraphs. */
export function Body({ text }: { text: string }) {
  return (
    <div className="adr-body">
      {text
        .split('\n')
        .filter((l) => l.trim())
        .map((l, i) =>
          l.startsWith('## ') ? (
            <h4 key={i}>{l.slice(3)}</h4>
          ) : l.startsWith('>') ? (
            <blockquote key={i}><Inline text={l.replace(/^>\s?/, '')} /></blockquote>
          ) : l.startsWith('- ') ? (
            <div key={i} className="adr-li"><Inline text={l.slice(2)} /></div>
          ) : (
            <p key={i}><Inline text={l} /></p>
          ),
        )}
    </div>
  );
}

/**
 * The decision log. After a decision, the room either goes one level down to
 * work out the decided elements, or hands the lower levels to agents.
 */
export function DecisionsPanel({ decisions, model, onOpen, onSelect }: { decisions: Decision[]; model: Model | null; onOpen: (id: string) => void; onSelect: (id: string) => void }) {
  const [open, setOpen] = useState<number | null>(null);
  const setStatus = (d: Decision, status: DecisionStatus) => api.setDecisionStatus(d.number, status).catch(report);
  // The highest decided element that has a level below it.
  const lower = (d: Decision) =>
    (['system', 'container'] as const).map((k) => d.elements.find((id) => model?.elements.find((e) => e.id === id)?.kind === k)).find(Boolean);

  if (decisions.length === 0)
    return <div className="empty-hint">No decisions yet. When the room decides something, the interpreter drafts a decision; accepting it records it here as an ADR in speculos/decisions/.</div>;
  return (
    <div className="decisions">
      {[...decisions].reverse().map((d) => {
        const down = lower(d);
        return (
          <div key={d.number} className={`adr ${d.status}`}>
            <button className="adr-head" aria-expanded={open === d.number} onClick={() => setOpen(open === d.number ? null : d.number)}>
              <span className="adr-num">{String(d.number).padStart(4, '0')}</span>
              <span className="adr-title">{d.title}</span>
              <span className={`adr-status ${d.status}`}>{d.status}</span>
            </button>
            {open === d.number && (
              <>
                <div className="muted small">
                  {d.date}
                  {d.deciders.length > 0 && ` · ${d.deciders.join(', ')}`}
                  {d.session ? ` · session ${String(d.session).padStart(4, '0')}` : ''}
                  {d.level ? ` · ${d.level} level` : ''} · {d.file}
                  {d.participants?.length ? <div className="dc-who">Present: {d.participants.join(', ')}</div> : null}
                </div>
                {d.elements.length > 0 && (
                  <div className="adr-elements">
                    {d.elements.map((id) => (
                      <button key={id} className="chip" onClick={() => onSelect(id)}>
                        {model?.elements.find((e) => e.id === id)?.name ?? id}
                      </button>
                    ))}
                  </div>
                )}
                <Body text={d.body} />
                {d.status === 'accepted' && (
                  <div className="sg-actions">
                    <button className="btn small primary" disabled={!down} title={down ? 'Work out the decided elements on the level below' : 'Nothing in this decision has a level below'} onClick={() => down && onOpen(down)}>
                      Go one level down
                    </button>
                    <button className="btn small" title="Let agents implement the lower levels" onClick={() => setStatus(d, 'implementing')}>
                      Hand to agents
                    </button>
                  </div>
                )}
                <label className="small muted">
                  Status{' '}
                  <select value={d.status} onChange={(e) => setStatus(d, e.target.value as DecisionStatus)}>
                    {NEXT.map((s) => (
                      <option key={s} value={s}>{s}</option>
                    ))}
                  </select>
                </label>
              </>
            )}
          </div>
        );
      })}
    </div>
  );
}
