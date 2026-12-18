// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { api } from './api';
import { DecisionsPanel } from './decisions';
import { HistoryPanel } from './history';
import { Inspector, VoicePanel } from './panels';
import styles from './styles.css?raw';
import { makePaint } from './theme';
import tokens from './tokens.css?raw';
import type { Decision, Model, Settings, Suggestion } from './types';
import { Checkbox, ConfirmButton, ReadOnlyArea, Select } from './ui';

beforeAll(() => {
  // What Radix needs and jsdom lacks.
  Element.prototype.hasPointerCapture = () => false;
  Element.prototype.releasePointerCapture = () => undefined;
  Element.prototype.scrollIntoView = () => undefined;
  Element.prototype.scrollTo = () => undefined;
  globalThis.ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
});

beforeEach(() => {
  vi.spyOn(api, 'ops').mockResolvedValue({ changes: [] } as never);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const pick = async (select: RegExp, option: string) => {
  await userEvent.click(screen.getByRole('combobox', { name: select }));
  await userEvent.click(await screen.findByRole('option', { name: option }));
};

const model = {
  name: 'Shop',
  elements: [
    { id: 'shop', kind: 'system', name: 'Shop' },
    { id: 'web', kind: 'container', name: 'Web', parent: 'shop', type: 'webapp', context: 'sales' },
  ],
  relationships: [],
  flows: [],
  contexts: [{ id: 'sales', name: 'Sales' }],
  terms: [],
} as unknown as Model;

const inspector = (id: string) => (
  <Inspector model={model} id={id} view="landscape" paint={makePaint(model, 'level')} onSelect={() => undefined} onOpen={() => undefined} onNavigate={() => undefined} />
);

describe('opening the web app', () => {
  const token = (name: string) => new RegExp(`${name}:\\s*(#[0-9a-f]{6});`, 'i').exec(tokens)?.[1].toLowerCase() ?? '';
  // WCAG relative luminance of a #rrggbb colour.
  const luminance = (hex: string) => {
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };

  it('the page background is pink', () => {
    // The page takes its background from the token, in light and dark alike...
    expect(/^body\s*\{[^}]*background:\s*var\(--page-bg\)/m.test(styles)).toBe(true);
    expect(tokens.match(/--page-bg:/g)).toHaveLength(1);
    expect(styles).not.toContain('--page-bg:');
    // ...and the token is pink (CSS `pink`).
    expect(token('--page-bg')).toBe('#ffc0cb');
  });

  it('the text on the pink page is dark enough to read', () => {
    const contrast = (luminance(token('--page-bg')) + 0.05) / (luminance(token('--page-text')) + 0.05);
    expect(contrast).toBeGreaterThan(7); // WCAG AAA for body text
  });
});

describe('Select', () => {
  it('reports the choice, and an empty value for the option that clears it', async () => {
    const onChange = vi.fn();
    render(<Select label="Fruit" value="apple" options={[{ value: '', label: 'none' }, { value: 'apple', label: 'Apple' }, { value: 'pear', label: 'Pear' }]} onChange={onChange} />);
    expect(screen.getByRole('combobox').textContent).toBe('Apple');
    await pick(/Fruit/, 'Pear');
    await pick(/Fruit/, 'none');
    expect(onChange.mock.calls).toEqual([['pear'], ['']]);
  });

  it('shows the placeholder for a value that is not an option', () => {
    render(<Select<string> label="Status" value="proposed" placeholder="proposed" options={['accepted']} onChange={() => undefined} />);
    expect(screen.getByRole('combobox').textContent).toBe('proposed');
  });
});

describe('ReadOnlyArea', () => {
  it('keeps Radix controls from opening or changing', async () => {
    const onChange = vi.fn();
    render(
      <ReadOnlyArea on>
        <Select label="Fruit" value="apple" options={['apple', 'pear']} onChange={onChange} />
        <Checkbox label="External" checked={false} onChange={onChange} />
      </ReadOnlyArea>,
    );
    await userEvent.click(screen.getByRole('combobox'));
    await userEvent.click(screen.getByRole('checkbox'));
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(onChange).not.toHaveBeenCalled();
  });
});

describe('ConfirmButton', () => {
  it('acts only after the question is confirmed', async () => {
    const onConfirm = vi.fn();
    render(<ConfirmButton question="Remove Web?" onConfirm={onConfirm}>Remove container</ConfirmButton>);
    await userEvent.click(screen.getByRole('button', { name: 'Remove container' }));
    await userEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(onConfirm).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole('button', { name: 'Remove container' }));
    await userEvent.click(screen.getByRole('button', { name: 'Remove' }));
    expect(onConfirm).toHaveBeenCalledOnce();
  });
});

describe('panels', () => {
  it('Inspector updates an element, also back to no context', async () => {
    render(inspector('web'));
    await pick(/Status/, 'deprecated');
    await pick(/Bounded context/, '—');
    expect(vi.mocked(api.ops).mock.calls).toEqual([
      [[{ op: 'update', target: 'web', set: { status: 'deprecated' } }]],
      [[{ op: 'update', target: 'web', set: { context: '' } }]],
    ]);
  });

  it('Inspector toggles External', async () => {
    render(inspector('shop'));
    await userEvent.click(screen.getByRole('checkbox', { name: 'External' }));
    expect(api.ops).toHaveBeenCalledWith([{ op: 'update', target: 'shop', set: { external: true } }]);
  });

  it('Decisions opens a decision and changes its status', async () => {
    const set = vi.spyOn(api, 'setDecisionStatus').mockResolvedValue(undefined as never);
    const d = { number: 6, title: 'Use Radix', status: 'accepted', date: '2026-12-17', deciders: [], elements: ['web'], body: '## Decision\nYes.', file: 'x.md' } as unknown as Decision;
    render(<DecisionsPanel decisions={[d]} model={model} onOpen={() => undefined} onSelect={() => undefined} />);
    expect(screen.queryByText('Yes.')).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: /Use Radix/ }));
    expect(screen.getByText('Yes.')).toBeTruthy();
    await pick(/Status/, 'implemented');
    expect(set).toHaveBeenCalledWith(6, 'implemented');
  });

  it('History picks a commit and goes back to the live model', async () => {
    vi.spyOn(api, 'gitLog').mockResolvedValue([{ rev: 'abc', short: 'abc', subject: 'First', author: 'A', date: '2026-12-17T00:00:00Z' }] as never);
    vi.spyOn(api, 'gitDiff').mockRejectedValue(new Error('no git'));
    const onPick = vi.fn();
    const panel = (rev: string | null) => <HistoryPanel refresh="1" rev={rev} diff={null} onPick={onPick} onSelect={() => undefined} />;
    const { rerender } = render(panel(null));
    await userEvent.click(await screen.findByRole('button', { name: /First/ }));
    rerender(panel('abc'));
    await userEvent.click(screen.getByRole('button', { name: /Live model/ }));
    expect(onPick.mock.calls).toEqual([['abc'], [null]]);
  });

  it('Session folds suggestions and applies one', async () => {
    const decide = vi.spyOn(api, 'decide').mockResolvedValue(undefined as never);
    const settings = { interpreter: 'rules', autoApply: false, voiceUrl: 'ws://x' } as unknown as Settings;
    const s = { id: 3, status: 'pending', summary: ['Add Cache'], source: 'rules', speaker: 'Ana', text: 'add a cache', ops: [] } as unknown as Suggestion;
    render(<VoicePanel model={model} settings={settings} transcript={[]} suggestions={[s]} />);
    expect(screen.queryByText(/add a cache/)).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: /Add Cache/ }));
    expect(screen.getByText(/add a cache/)).toBeTruthy();
    await userEvent.click(screen.getByRole('button', { name: 'Apply' }));
    expect(decide).toHaveBeenCalledWith(3, true);
  });
});
