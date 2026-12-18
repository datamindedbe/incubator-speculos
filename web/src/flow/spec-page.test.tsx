// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { specState, SpecView } from './spec';
import type { Outcome, SpecReport } from '../types';

afterEach(cleanup);

const requirement = (id: string, outcome: Outcome) => ({
  id,
  text: `${id} must hold.`,
  outcome,
  scenarios: [{ name: `Scenario of ${id}`, steps: ['Given it is Monday', 'Then the digest is sent'], outcome }],
});
const spec: SpecReport = {
  id: 'digest',
  title: 'Weekly digest',
  owner: 'Mathias',
  why: 'Leads want one overview.',
  errors: [],
  requirements: [requirement('R1', 'passed'), requirement('R2', 'failed'), requirement('R3', 'not-run')],
};

describe('the spec page', () => {
  it('marks each requirement passed, failed or not run', () => {
    render(<SpecView spec={spec} />);
    const items = within(screen.getByRole('list', { name: 'Requirements' })).getAllByRole('listitem');
    const shown = items.map((li) => li.querySelector('summary .fw-tag')?.textContent);
    expect(shown).toEqual(['Passed', 'Failed', 'Not run']);
  });

  it('opens a requirement to show its scenarios, and only edits drafts', () => {
    const { rerender } = render(<SpecView spec={spec} />);
    const details = screen.getByText('R1').closest('details')!;
    expect(details.open).toBe(false);
    fireEvent.click(screen.getByText('R1'));
    expect(within(details).getByText('Given it is Monday')).toBeTruthy();
    expect(screen.queryByText('Edit requirements')).toBeNull();
    rerender(<SpecView spec={spec} feature={3} />);
    expect(screen.getByText('Edit requirements')).toBeTruthy();
  });

  it('sums a spec up, and never calls an incomplete one passed', () => {
    const only = (o: Outcome, errors: string[] = []) => specState({ ...spec, errors, requirements: [requirement('R1', o)] }).text;
    expect(only('passed')).toBe('1 passed');
    expect(only('passed', ['R2 has no scenario'])).toBe('not complete');
    expect(only('failed', ['R2 has no scenario'])).toBe('1 failed');
    expect(only('not-run')).toBe('0 of 1 passed');
  });
});
