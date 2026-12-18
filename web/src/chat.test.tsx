// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeAll, expect, it, vi } from 'vitest';
import { ChatPanel } from './chat';

// The real CopilotKit chat; only the agent behind it is fake.

beforeAll(() => {
  // What CopilotKit needs and jsdom lacks.
  Element.prototype.scrollTo = () => undefined;
  globalThis.ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const RESULT = 'Shop <b>bold</b>';

const run = (threadId: string, runId: string) => [
  { type: 'RUN_STARTED', threadId, runId },
  { type: 'REASONING_START', messageId: 'r1' },
  { type: 'REASONING_MESSAGE_START', messageId: 'r1', role: 'reasoning' },
  { type: 'REASONING_MESSAGE_CONTENT', messageId: 'r1', delta: 'I should read the model first.' },
  { type: 'REASONING_MESSAGE_END', messageId: 'r1' },
  { type: 'REASONING_END', messageId: 'r1' },
  { type: 'TOOL_CALL_START', toolCallId: 't1', toolCallName: 'Bash', parentMessageId: 'a1' },
  { type: 'TOOL_CALL_ARGS', toolCallId: 't1', delta: '{"command":"speculos show"}' },
  { type: 'TOOL_CALL_END', toolCallId: 't1' },
  { type: 'TOOL_CALL_RESULT', messageId: 'm1', toolCallId: 't1', content: RESULT, role: 'tool' },
  { type: 'TEXT_MESSAGE_START', messageId: 'a2', role: 'assistant' },
  { type: 'TEXT_MESSAGE_CONTENT', messageId: 'a2', delta: 'There is one system.' },
  { type: 'TEXT_MESSAGE_END', messageId: 'a2' },
  { type: 'RUN_FINISHED', threadId, runId },
];

it('shows reasoning and tool calls collapsed, and a result as plain text', async () => {
  const runs: string[] = [];
  vi.stubGlobal('fetch', async (_url: unknown, init?: RequestInit) => {
    const body = String(init?.body ?? '');
    if (!body.includes('"runId"')) return Response.json({ version: '1', agents: { default: { name: 'default', description: '' } } });
    runs.push(body);
    const sent = JSON.parse(body);
    const { threadId, runId } = sent.body ?? sent;
    return new Response(run(threadId, runId).map((e) => `data: ${JSON.stringify(e)}\n\n`).join(''), { headers: { 'content-type': 'text/event-stream' } });
  });
  const onError = vi.fn();
  render(<ChatPanel url="http://agent.test/api/copilotkit" view="containers:shop" selected={null} lens="level" rev={null} onShow={() => ''} onError={onError} />);
  await userEvent.type(await screen.findByPlaceholderText(/Ask about the architecture/), 'What is here?{Enter}');
  await screen.findByText('There is one system.', undefined, { timeout: 5000 });

  // The question goes out with what the user is looking at.
  expect(runs).toHaveLength(1);
  expect(runs[0]).toContain('What is here?');
  expect(runs[0]).toContain('containers:shop');

  const expanded = (name: RegExp) => screen.getByRole('button', { name }).getAttribute('aria-expanded');
  expect(expanded(/Thought for/)).toBe('false');
  expect(expanded(/Used 1 tool/)).toBe('false');

  await userEvent.click(screen.getByRole('button', { name: /Used 1 tool/ }));
  expect(expanded(/Used 1 tool/)).toBe('true');
  const call = screen.getByTestId('copilot-tool-render');
  expect(call.querySelector('button')?.getAttribute('aria-expanded')).toBe('false');
  await userEvent.click(call.querySelector('button')!);
  expect(call.querySelector('button')?.getAttribute('aria-expanded')).toBe('true');
  expect(call.textContent).toContain(RESULT);
  expect(call.querySelector('b')).toBeNull();
  expect(onError).not.toHaveBeenCalled();
});
