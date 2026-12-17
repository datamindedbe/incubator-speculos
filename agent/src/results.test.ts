import assert from 'node:assert/strict';
import { test } from 'node:test';
import { AbstractAgent } from '@ag-ui/client';
import { EventType, type BaseEvent } from '@ag-ui/core';
import { from, type Observable } from 'rxjs';

process.env.TEST_API_KEY = 'sk-very-secret-value';
const { cleanEvent, cleanResult, cleanResults } = await import('./results.js');

test('cuts at 2,000 characters, once', () => {
  assert.equal(cleanResult('x'.repeat(2000)), 'x'.repeat(2000));
  const cut = cleanResult('x'.repeat(2500));
  assert.equal(cut, `${'x'.repeat(2000)}… [truncated, 500 more characters]`);
  assert.equal(cleanResult(cut), cut);
  // Output that merely ends like the marker is still cut.
  assert.ok(cleanResult('y'.repeat(9000) + '… [truncated, 1 more characters]').length < 2100);
});

test('hides environment secrets, also across the cut', () => {
  assert.equal(cleanResult('key=sk-very-secret-value'), 'key=[hidden]');
  assert.ok(!cleanResult('x'.repeat(1990) + 'sk-very-secret-value' + 'x'.repeat(50)).includes('sk-very'));
});

const long = `sk-very-secret-value${'x'.repeat(5000)}`;
const events = [
  { type: EventType.RUN_STARTED, threadId: 't', runId: 'r' },
  { type: EventType.TOOL_CALL_START, toolCallId: 'c', toolCallName: 'Bash' },
  { type: EventType.TOOL_CALL_END, toolCallId: 'c' },
  { type: EventType.TOOL_CALL_RESULT, messageId: 'm', toolCallId: 'c', role: 'tool', content: long, rawEvent: { content: long } },
  { type: EventType.MESSAGES_SNAPSHOT, messages: [{ id: 'm', role: 'tool', toolCallId: 'c', content: long }] },
  { type: EventType.RUN_FINISHED, threadId: 't', runId: 'r' },
] as BaseEvent[];

class Fake extends AbstractAgent {
  run(): Observable<BaseEvent> {
    return from(events);
  }
}

test('cleans every event, also on the clone the runtime makes per request', async () => {
  const agent = new Fake({ agentId: 'fake' });
  agent.use(cleanResults);
  const seen: BaseEvent[] = [];
  await (agent.clone() as Fake).runAgent({}, { onEvent: ({ event }) => void seen.push(event) });
  const results = seen.filter((e) => e.type === EventType.TOOL_CALL_RESULT || e.type === EventType.MESSAGES_SNAPSHOT);
  assert.equal(results.length, 2);
  for (const event of results) {
    const json = JSON.stringify(event);
    assert.ok(json.length < 2300 && json.includes('truncated') && !json.includes('sk-very'), json.slice(0, 200));
  }
  assert.equal((results[0] as BaseEvent & { toolCallId: string }).toolCallId, 'c');
});

test('cuts results made of parts', () => {
  const event = cleanEvent({ ...events[3], content: [{ type: 'text', text: long }] } as BaseEvent) as BaseEvent & { content: string };
  assert.ok(event.content.length < 2100 && !event.content.includes('sk-very'));
});
