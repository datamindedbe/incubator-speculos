// A tiny, safe Markdown renderer: React elements only, never raw HTML.
// Blocks: headings, bullet and numbered lists, quotes, code fences, paragraphs.
// Inline: **bold**, *italic*, `code`, [links](https://…).
import type { ReactNode } from 'react';

function inline(text: string, key = 0): ReactNode[] {
  const out: ReactNode[] = [];
  const re = /(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\([^)\s]+\)|\*[^*\s][^*]*\*|_[^_\s][^_]*_)/g;
  let last = 0;
  let m: RegExpExecArray | null;
  let k = key;
  while ((m = re.exec(text))) {
    if (m.index > last) out.push(text.slice(last, m.index));
    const t = m[0];
    if (t.startsWith('**')) out.push(<strong key={k++}>{inline(t.slice(2, -2), k * 100)}</strong>);
    else if (t.startsWith('`')) out.push(<code key={k++}>{t.slice(1, -1)}</code>);
    else if (t.startsWith('[')) {
      const [, label, href] = t.match(/^\[([^\]]+)\]\(([^)\s]+)\)$/)!;
      const safe = /^(https?:|#|\/)/.test(href) ? href : undefined;
      out.push(
        safe ? (
          <a key={k++} href={safe} target={safe.startsWith('http') ? '_blank' : undefined} rel="noreferrer">
            {label}
          </a>
        ) : (
          label
        ),
      );
    } else out.push(<em key={k++}>{t.slice(1, -1)}</em>);
    last = m.index + t.length;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

/** "Three things: 1) a, 2) b, 3) c" on one line becomes a lead-in and a numbered list. */
function unrollInlineList(text: string): string {
  if (text.includes('\n')) return text;
  const parts = text.split(/\s(?=\d[).]\s)/);
  if (parts.length < 3) return text;
  const [lead, ...items] = parts;
  if (!items.every((p, i) => p.startsWith(`${i + 1}`))) return text;
  return `${lead.trim()}\n\n${items.map((p) => `${p.replace(/^(\d)[).]\s/, '$1. ').replace(/[,;]\s*(and\s*)?$/, '')}`).join('\n')}`;
}

export function Md({ text, className }: { text: string; className?: string }) {
  const lines = unrollInlineList(text.replace(/\r/g, '')).split('\n');
  const blocks: ReactNode[] = [];
  let i = 0;
  let k = 0;
  while (i < lines.length) {
    const l = lines[i];
    if (!l.trim()) {
      i++;
      continue;
    }
    if (l.startsWith('```')) {
      const code: string[] = [];
      i++;
      while (i < lines.length && !lines[i].startsWith('```')) code.push(lines[i++]);
      i++;
      blocks.push(<pre key={k++}>{code.join('\n')}</pre>);
      continue;
    }
    const h = l.match(/^(#{1,4})\s+(.*)$/);
    if (h) {
      const level = h[1].length;
      blocks.push(level <= 1 ? <h3 key={k++}>{inline(h[2])}</h3> : <h4 key={k++}>{inline(h[2])}</h4>);
      i++;
      continue;
    }
    if (/^\s*([-*•·]|\d+[.)])\s+/.test(l)) {
      const ordered = /^\s*\d+[.)]\s+/.test(l);
      const items: string[] = [];
      while (i < lines.length && /^\s*([-*•·]|\d+[.)])\s+/.test(lines[i])) {
        let item = lines[i].replace(/^\s*([-*•·]|\d+[.)])\s+/, '');
        i++;
        // Continuation lines, indented.
        while (i < lines.length && /^\s{2,}\S/.test(lines[i]) && !/^\s*([-*•·]|\d+[.)])\s+/.test(lines[i])) item += ` ${lines[i++].trim()}`;
        items.push(item);
      }
      const lis = items.map((t, n) => <li key={n}>{inline(t)}</li>);
      blocks.push(ordered ? <ol key={k++}>{lis}</ol> : <ul key={k++}>{lis}</ul>);
      continue;
    }
    if (l.startsWith('>')) {
      const q: string[] = [];
      while (i < lines.length && lines[i].startsWith('>')) q.push(lines[i++].replace(/^>\s?/, ''));
      blocks.push(<blockquote key={k++}>{inline(q.join(' '))}</blockquote>);
      continue;
    }
    const p: string[] = [];
    while (i < lines.length && lines[i].trim() && !/^(#{1,4}\s|```|>|\s*([-*•·]|\d+[.)])\s+)/.test(lines[i])) p.push(lines[i++].trim());
    blocks.push(<p key={k++}>{inline(p.join(' '))}</p>);
  }
  return <div className={`fw-md${className ? ` ${className}` : ''}`}>{blocks}</div>;
}
