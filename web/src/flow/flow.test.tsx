// @vitest-environment jsdom
import { cleanup, render } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { Md } from './md';
import { isAdr, needOf } from './util';
import type { AgentInfo, Decision } from '../types';
import { BuildLog } from './session';

afterEach(cleanup);

describe('Md', () => {
  it('renders lists, bold and code, and never raw HTML', () => {
    const { container } = render(<Md text={'Two things:\n\n- **owner** first\n- then `GET /assets`\n\n<script>x</script>'} />);
    expect(container.querySelectorAll('li')).toHaveLength(2);
    expect(container.querySelector('strong')?.textContent).toBe('owner');
    expect(container.querySelector('code')?.textContent).toBe('GET /assets');
    expect(container.querySelector('script')).toBeNull();
  });
  it('turns an inline 1) 2) 3) sequence into a numbered list', () => {
    const { container } = render(<Md text="Three questions: 1) what counts as success, 2) who owns it, 3) whom we ping" />);
    expect(container.querySelectorAll('ol li')).toHaveLength(3);
    expect(container.querySelector('p')?.textContent).toBe('Three questions:');
  });
  it('drops unsafe links', () => {
    const { container } = render(<Md text="[x](javascript:alert(1))" />);
    expect(container.querySelector('a')).toBeNull();
  });
});

describe('gate and decisions', () => {
  it('says gate items in plain language', () => {
    expect(needOf('Owner is filled')).toMatchObject({ fill: { kind: 'role', role: 'Owner' } });
    expect(needOf('Outcome has at least one item').fill).toMatchObject({ kind: 'section', section: 'Outcome' });
  });
  it('tells ADRs from DRs', () => {
    const d = { number: 1, feature: 3 } as Decision;
    expect(isAdr(d)).toBe(false);
    expect(isAdr({ ...d, scope: 'architecture' })).toBe(true);
    expect(isAdr({ number: 2 } as Decision)).toBe(false);
  });
});

describe('BuildLog', () => {
  it('shows every step of the Implementer, only in the room it builds for', () => {
    const agents = [{ agent: { id: 'implementer' }, run: { status: 'running', feature: 4, log: ['started', 'Bash cargo test'], at: 0 } }] as unknown as AgentInfo[];
    const { container } = render(<BuildLog agents={agents} feature={4} />);
    expect([...container.querySelectorAll('li')].map((l) => l.textContent)).toEqual(['started', 'Bash cargo test']);
    expect(render(<BuildLog agents={agents} feature={3} />).container.textContent).toBe('');
  });
});

describe('the preparing agent shows as the moderator', () => {
  it('renames Scout and bellboy', async () => {
    const { shownName, scrubNames, isAgentId } = await import('./util');
    expect(shownName('Scout')).toBe('Moderator');
    expect(shownName('bellboy')).toBe('Moderator');
    expect(shownName('Sofie')).toBe('Sofie');
    expect(scrubNames('Scout drafted it')).toBe('Moderator drafted it');
    expect(isAgentId('Scout')).toBe(true);
  });
});
