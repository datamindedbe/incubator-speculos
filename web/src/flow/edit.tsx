// Diffs and editing: the Diff overlay (spec, architecture, code), spec sections
// you can edit inline, a decision's detail with Edit, and a small file editor.
// Endpoints that are not there yet show a calm note instead of failing.
import { useEffect, useState } from 'react';
import { api, report } from '../api';
import type { Decision, DecisionEdit, DecisionStatus, Feature, FeatureFile, FeatureFileText, Level, Model, SpecDiff } from '../types';
import { Icon } from './faces';
import { Md } from './md';
import { drLabel, FLOOR_NAME, floorInfo, isAdr, myName, viewForFloor } from './util';
import { StageDiff, type DiffInput } from '../room/diff';
import '../room/room.css';


// ---------------------------------------------------------------------------
// Diff
// ---------------------------------------------------------------------------

export function DiffSheet({ f, level, floors, model, decisions, onClose }: { f: Feature; level: Level; floors: Level[]; model: Model | null; decisions: Decision[]; onClose: () => void }) {
  // The floor the room is on; the other floors have their own moment.
  const floor = level;
  void floors;
  const [what, setWhat] = useState<'stage' | 'spec'>('stage');
  const [since, setSince] = useState<'gate' | 'commit'>('gate');
  const owner = Object.values(f.crew ?? {}).map((c) => c?.Owner).filter((o): o is string => !!o).map((o) => o.replace(/^proxy:(.+)$/, "$1's cat"));
  const input: DiffInput = {
    feature: f.number,
    level: floor,
    view: viewForFloor(floor, model),
    intake: { owner: [...new Set(owner)], why: f.why, what: [f.what, f.issue].filter((x): x is string => !!x) },
    decisions: decisions.filter((d) => d.feature === f.number),
    model,
  };
  return (
    <div className="fw-scrim" onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div className="fw-card fw-sheet fw-wide fw-diffsheet" role="dialog" aria-label="Diff">
        <div className="fw-gtop">
          <h3>What changes on the {FLOOR_NAME[floor]} floor</h3>
          <span className="fw-sp" />
          <button className="fw-iconbtn" onClick={onClose} aria-label="Close">
            <Icon name="close" />
          </button>
        </div>
        <div className="fw-difftabs">
          <span className="fw-sp" />
          <div className="fw-seg">
            <button className={what === 'stage' ? 'cur' : ''} onClick={() => setWhat('stage')}>
              {floor === 'idea' ? 'Intake' : floor === 'domain' ? 'Language' : floor === 'code' ? 'Code' : floor === 'component' ? 'Interfaces' : 'Diagram'}
            </button>
            <button className={what === 'spec' ? 'cur' : ''} onClick={() => setWhat('spec')}>
              Spec text
            </button>
          </div>
          {what === 'spec' && (
            <div className="fw-seg">
              <button className={since === 'gate' ? 'cur' : ''} onClick={() => setSince('gate')}>
                Since last gate
              </button>
              <button className={since === 'commit' ? 'cur' : ''} onClick={() => setSince('commit')}>
                Since last commit
              </button>
            </div>
          )}
        </div>
        <div className="fw-diffbody">{what === 'stage' ? <StageDiff key={floor} input={input} /> : <SpecDiffView f={f} floor={floor} since={since} />}</div>
      </div>
    </div>
  );
}

function SpecDiffView({ f, floor, since }: { f: Feature; floor: Level; since: 'gate' | 'commit' }) {
  const [d, setD] = useState<SpecDiff | null | undefined>(undefined);
  useEffect(() => {
    setD(undefined);
    api
      .specDiff(f.number, floor, since)
      .then((j) => setD(j && Array.isArray(j.hunks) ? j : null))
      .catch(() => setD(null));
  }, [f.number, floor, since, f]);
  if (d === undefined) return <p className="fw-muted">Loading…</p>;
  if (d === null) {
    const fl = floorInfo(f, floor);
    return (
      <div className="fw-difflines">
        <p className="fw-muted">No diff from the server; this is the {FLOOR_NAME[floor]} spec as it stands.</p>
        {fl?.sections.map(([name, items]) => (
          <div key={name}>
            <div className="fw-dsec">{name}</div>
            {items.map((i) => (
              <div key={i} className="fw-dl add">
                + {i}
              </div>
            ))}
          </div>
        ))}
      </div>
    );
  }
  const what = d.base === 'empty' ? 'There was nothing before; all of it is new.' : since === 'gate' ? 'Since the last gate.' : 'Since the last commit.';
  if (!d.added && !d.removed) return <p className="fw-muted">No changes {since === 'gate' ? 'since the last gate' : 'since the last commit'}.</p>;
  return (
    <div className="fw-difflines">
      <p className="fw-muted">
        {what} {d.added} added, {d.removed} removed.
      </p>
      {d.hunks.map((h, i) =>
        h.op === 'same' ? (
          /^#/.test(h.text) ? (
            <div key={i} className="fw-dsec">
              {h.text.replace(/^#+\s*/, '')}
            </div>
          ) : null
        ) : (
          <div key={i} className={`fw-dl ${h.op}`}>
            {h.op === 'add' ? '+' : '−'} {h.text}
          </div>
        ),
      )}
    </div>
  );
}



// ---------------------------------------------------------------------------
// Spec sections, editable inline
// ---------------------------------------------------------------------------

export function SpecSections({ f, level, editable }: { f: Feature; level: Level; editable: boolean }) {
  const fl = floorInfo(f, level);
  if (!fl) return <p className="fw-muted">No spec for this floor.</p>;
  return (
    <>
      {fl.sections.map(([name, items]) => (
        <section key={name} className="fw-specsec">
          <h2>
            {name}
            {fl.required?.includes(name) && <span className="fw-muted fw-small"> · required</span>}
          </h2>
          {fl.forms?.[name] && <p className="fw-form">Each item: {fl.forms[name]}</p>}
          {items.length ? (
            <ul>
              {items.map((i) => (
                <SpecItem key={i} feature={f.number} level={level} section={name} text={i} editable={editable} />
              ))}
            </ul>
          ) : (
            <p className="fw-muted">Nothing yet.</p>
          )}
          {editable && <AddItem feature={f.number} level={level} section={name} form={fl.forms?.[name]} />}
        </section>
      ))}
    </>
  );
}

function SpecItem({ feature, level, section, text, editable }: { feature: number; level: Level; section: string; text: string; editable: boolean }) {
  const [editing, setEditing] = useState(false);
  const [v, setV] = useState(text);
  if (editing)
    return (
      <li>
        <form
          className="fw-fill"
          onSubmit={(e) => {
            e.preventDefault();
            const t = v.trim();
            if (!t || t === text) return setEditing(false);
            api.specItem({ feature, level, section, replace: { old: text, new: t } }).then(() => setEditing(false), report);
          }}
        >
          <input className="fw-input" autoFocus value={v} onChange={(e) => setV(e.target.value)} />
          <button className="fw-btn fw-primary">Save</button>
          <button type="button" className="fw-quietlink" onClick={() => setEditing(false)}>
            Cancel
          </button>
        </form>
      </li>
    );
  return (
    <li className="fw-specitem">
      <Md text={text} />
      {editable && (
        <span className="fw-itemacts">
          <button className="fw-quietlink" onClick={() => (setV(text), setEditing(true))}>
            Edit
          </button>
          <button className="fw-quietlink" onClick={() => api.specItem({ feature, level, section, remove: text }).catch(report)}>
            Remove
          </button>
        </span>
      )}
    </li>
  );
}

function AddItem({ feature, level, section, form }: { feature: number; level: Level; section: string; form?: string }) {
  const [v, setV] = useState('');
  return (
    <form
      className="fw-additem"
      onSubmit={(e) => {
        e.preventDefault();
        if (v.trim()) api.specItem({ feature, level, section, add: v.trim() }).then(() => setV(''), report);
      }}
    >
      <input className="fw-input" placeholder={form ?? `Add to ${section.toLowerCase()}…`} value={v} onChange={(e) => setV(e.target.value)} />
    </form>
  );
}

// ---------------------------------------------------------------------------
// A decision: read, edit, promote
// ---------------------------------------------------------------------------

const PARTS = ['Context and problem statement', 'Decision', 'Consequences'];
const FIELD: Record<string, 'context' | 'decision' | 'contract' | 'consequences'> = {
  'context and problem statement': 'context',
  context: 'context',
  decision: 'decision',
  'decision outcome': 'decision',
  contract: 'contract',
  consequences: 'consequences',
};
function splitBody(body: string): Record<string, string> {
  const out: Record<string, string> = {};
  let cur = '';
  for (const l of body.split('\n')) {
    const h = l.match(/^##\s+(.*)$/);
    if (h) {
      cur = h[1].trim();
      out[cur] = '';
    } else if (cur) out[cur] += `${l}\n`;
  }
  for (const k of Object.keys(out)) out[k] = out[k].trim();
  return out;
}

export function DecisionDetail({ d, onClose }: { d: Decision; onClose: () => void }) {
  const [editing, setEditing] = useState(false);
  const parts = splitBody(d.body);
  const keys = [...PARTS.filter((p) => !Object.keys(parts).some((k) => FIELD[k.toLowerCase()] === FIELD[p.toLowerCase()])), ...Object.keys(parts).filter((k) => FIELD[k.toLowerCase()])];
  const [title, setTitle] = useState(d.title);
  const [status, setStatus] = useState<DecisionStatus>(d.status);
  const [vals, setVals] = useState<Record<string, string>>(parts);
  const [err, setErr] = useState<string | null>(null);
  const save = async () => {
    const edit: DecisionEdit = { title, status, by: myName() || undefined };
    for (const k of keys) {
      const field = FIELD[k.toLowerCase()];
      if (field) edit[field] = (vals[k] ?? '').trim();
    }
    try {
      await api.editDecision(d.number, edit);
      setEditing(false);
      setErr(null);
    } catch (x) {
      setErr(x instanceof Error ? x.message : 'The server could not save it.');
    }
  };
  return (
    <div className="fw-scrim" onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div className="fw-card fw-sheet fw-wide" role="dialog" aria-label="Decision">
        <div className="fw-gtop">
          <span className={isAdr(d) ? 'fw-adrlabel' : 'fw-drlabel'}>{drLabel(d)}</span>
          {editing ? <input className="fw-input" value={title} onChange={(e) => setTitle(e.target.value)} /> : <h3>{d.title}</h3>}
          <span className="fw-sp" />
          <button className="fw-iconbtn" onClick={onClose} aria-label="Close">
            <Icon name="close" />
          </button>
        </div>
        <div className="fw-rowacts fw-mb">
          {editing ? (
            <select className="fw-select" value={status} onChange={(e) => setStatus(e.target.value as DecisionStatus)} aria-label="Status">
              {(['proposed', 'accepted', 'rejected', 'implementing', 'implemented', 'superseded'] as DecisionStatus[]).map((s) => (
                <option key={s}>{s}</option>
              ))}
            </select>
          ) : (
            <span className="fw-muted">
              {d.status} · {d.date}
              {d.level ? ` · ${FLOOR_NAME[d.level]}` : ''}
            </span>
          )}
          <span className="fw-sp" />
          {!editing && (
            <>
              {isAdr(d) ? (
                <button className="fw-quietlink" onClick={() => api.demote(d.number).catch(report)}>
                  Make it a DR
                </button>
              ) : (
                <button className="fw-link" onClick={() => api.promote(d.number).catch(report)}>
                  Promote to ADR
                </button>
              )}
              <button className="fw-btn" onClick={() => setEditing(true)}>
                Edit
              </button>
            </>
          )}
        </div>
        {editing ? (
          <div className="fw-editparts">
            {keys.map((k) => (
              <label key={k}>
                <span className="fw-label">{k}</span>
                <textarea className="fw-input" rows={4} value={vals[k] ?? ''} onChange={(e) => setVals({ ...vals, [k]: e.target.value })} />
              </label>
            ))}
            {err && <p className="fw-bad">{err}</p>}
            <div className="fw-acts">
              <button className="fw-btn fw-ghost" onClick={() => (setEditing(false), setVals(parts), setTitle(d.title), setStatus(d.status))}>
                Cancel
              </button>
              <span className="fw-sp" />
              <button className="fw-btn fw-primary" onClick={save}>
                Save
              </button>
            </div>
          </div>
        ) : (
          <Md className="fw-adr" text={d.body.replace(/^#\s.*\n/, '')} />
        )}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------

const KIND: Record<string, string> = { spec: 'spec', gate: 'gate', decisions: 'decisions', scenarios: 'scenarios', log: 'event log', doc: 'notes' };

export function FilesSection({ f, floors }: { f: Feature; floors?: Level[] }) {
  const [files, setFiles] = useState<FeatureFile[] | null | undefined>(undefined);
  const [open, setOpen] = useState<string | null>(null);
  useEffect(() => {
    api
      .featureFiles(f.number)
      .then((j) => setFiles(Array.isArray(j) ? j : null))
      .catch(() => setFiles(null));
  }, [f.number, open]);
  if (files === undefined) return <p className="fw-muted">Loading…</p>;
  if (files === null) return <p className="fw-muted">The server does not list this feature's files yet.</p>;
  return (
    <>
      {files.filter((x) => !x.floor || !floors || floors.includes(x.floor)).map((x) => (
        <div key={x.path} className="fw-specrow">
          <Icon name="doc" className="fw-muted" />
          <span className="fw-xx">
            <code>{x.path}</code>{' '}
            <span className="fw-muted">
              · {KIND[x.kind] ?? x.kind}
              {x.floor ? ` · ${FLOOR_NAME[x.floor]}` : ''}
              {x.exists ? '' : ' · not there yet'}
            </span>
          </span>
          {x.editable ? (
            <button className="fw-link" onClick={() => setOpen(x.path)}>
              {x.exists ? 'Edit file' : 'Create'}
            </button>
          ) : (
            x.exists && (
              <button className="fw-quietlink" onClick={() => setOpen(x.path)}>
                View
              </button>
            )
          )}
        </div>
      ))}
      {open && <FileEditor f={f} path={open} onClose={() => setOpen(null)} />}
    </>
  );
}

function FileEditor({ f, path, onClose }: { f: Feature; path: string; onClose: () => void }) {
  const [file, setFile] = useState<FeatureFileText | null>(null);
  const [text, setText] = useState('');
  const [preview, setPreview] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  useEffect(() => {
    api.featureFile(f.number, path).then(
      (j) => {
        setFile(j);
        setText(j.text);
        if (!j.editable) setPreview(true);
      },
      () => setNote('Could not open the file.'),
    );
  }, [f.number, path]);
  const save = async () => {
    if (!file) return;
    try {
      const r = await api.saveFeatureFile(f.number, path, text, file.hash, myName() || undefined);
      if ('conflict' in r) {
        setFile({ ...file, hash: r.hash, text: r.text });
        return setNote('Someone changed this file since you opened it. Your text is still here; Save again to overwrite theirs, or Cancel to keep it.');
      }
      onClose();
    } catch (x) {
      setNote(x instanceof Error ? x.message : 'The server could not save it.');
    }
  };
  const editable = file?.editable ?? false;
  return (
    <div className="fw-scrim" onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div className="fw-card fw-sheet fw-wide" role="dialog" aria-label={`Edit ${path}`}>
        <div className="fw-gtop">
          <code>{path}</code>
          <span className="fw-sp" />
          {editable && (
            <div className="fw-seg">
              <button className={!preview ? 'cur' : ''} onClick={() => setPreview(false)}>
                Edit
              </button>
              <button className={preview ? 'cur' : ''} onClick={() => setPreview(true)}>
                Preview
              </button>
            </div>
          )}
          <button className="fw-iconbtn" onClick={onClose} aria-label="Close">
            <Icon name="close" />
          </button>
        </div>
        {preview ? (
          /\.(md|markdown)$/i.test(path) ? <Md text={text} /> : <pre className="fw-code">{text}</pre>
        ) : (
          <textarea className="fw-input fw-editor" value={text} onChange={(e) => setText(e.target.value)} spellCheck={false} />
        )}
        {note && <p className="fw-bad">{note}</p>}
        {editable && (
          <div className="fw-acts">
            <button className="fw-btn fw-ghost" onClick={onClose}>
              Cancel
            </button>
            <span className="fw-sp" />
            <button className="fw-btn fw-primary" onClick={save} disabled={!file}>
              Save
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
