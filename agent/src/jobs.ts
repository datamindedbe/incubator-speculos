// Jobs for the Code floor: the speculOS server asks the Claude Agent SDK to
// build a feature in a git worktree of its own and to commit the change.
//
// POST /api/jobs/implement answers with JSON lines, one event per line:
//   {type: "step", text}            a tool call, in one short line
//   {type: "todos", todos}          the agent's task list (TodoWrite)
//   {type: "text", text}            something the agent said
//   {type: "done", ok, summary, testsPassed, commits, diffStat, ms, tokens, costUsd, error?}
//
// The agent edits, runs tests and commits. It never pushes and never calls
// GitHub: the server does that, and only when it is not a dry run.

import { execFileSync } from 'node:child_process';
import { existsSync, realpathSync } from 'node:fs';
import { isAbsolute, relative, resolve, sep } from 'node:path';
import { query, type CanUseTool } from '@anthropic-ai/claude-agent-sdk';

export type ImplementJob = {
  feature: number;
  title: string;
  why?: string;
  what?: string;
  issue?: string;
  /** Every floor's spec, as Markdown. */
  specs: string;
  /** The feature's decisions (DRs) and the house rules (ADRs), as Markdown. */
  decisions: string;
  /** Gherkin scenarios (.feature files), if any. */
  scenarios?: string;
  /** The git worktree to work in. */
  workdir: string;
  branch: string;
  /** The commit the branch started from: commits after it are the change. */
  base: string;
  dryRun?: boolean;
  model?: string;
};

export type JobEvent =
  | { type: 'step'; text: string }
  | { type: 'todos'; todos: unknown }
  | { type: 'text'; text: string }
  | {
      type: 'done';
      ok: boolean;
      summary: string;
      testsPassed: boolean | null;
      commits: string[];
      diffStat: string;
      ms: number;
      tokens: { prompt: number; completion: number };
      costUsd: number;
      /** The model the job ran on, to price its tokens when costUsd is missing. */
      model: string;
      error?: string;
    };

const defaultModel = process.env.SPECULOS_IMPLEMENT_MODEL ?? 'claude-opus-5-5';

/** Shell commands the agent may not run: pushing, GitHub, the network, installs, staging everything. */
export const BLOCKED =
  /\bgit\s+(push|remote|fetch|pull|config\s+--global)\b|(^|[\s;&|(`])gh(\s|$)|\bcurl\b|\bwget\b|\bssh\b|\bnpm\s+(i|install|ci|update|publish)\b|\bgit\s+add\s+(-A|--all|\.(\s|$))|\bgit\s+commit\s+(-\w*a|--all)\b/;

function git(cwd: string, args: string[]): string {
  try {
    return execFileSync('git', args, { cwd, encoding: 'utf8', env: { ...process.env, GIT_TERMINAL_PROMPT: '0' } }).trim();
  } catch {
    return '';
  }
}

/** A job may only work in a git worktree that speculOS made. */
export function checkWorkdir(workdir: string): string | null {
  if (!isAbsolute(workdir) || !existsSync(workdir)) return 'workdir must be an existing absolute path';
  if (!realpathSync(workdir).split(sep).includes('.speculos-worktrees')) return 'workdir must be under a .speculos-worktrees folder';
  if (!existsSync(resolve(workdir, '.git'))) return 'workdir is not a git worktree';
  return null;
}

function inside(root: string, p: string): boolean {
  const rel = relative(root, resolve(root, p));
  return rel === '' || (!rel.startsWith('..') && !isAbsolute(rel));
}

function permissions(root: string): CanUseTool {
  return async (tool, input) => {
    if (tool === 'Bash') {
      const cmd = String(input.command ?? '');
      if (BLOCKED.test(cmd)) {
        return {
          behavior: 'deny',
          message:
            'Not allowed here: no pushing, no gh, no network, no installs, and stage files by name (no git add -A or commit -a). The server pushes and opens the pull request.',
        };
      }
      return { behavior: 'allow', updatedInput: input };
    }
    for (const key of ['file_path', 'path', 'notebook_path']) {
      const p = input[key];
      if (typeof p === 'string' && p && !inside(root, p)) {
        return { behavior: 'deny', message: `Stay in the worktree ${root}.` };
      }
    }
    return { behavior: 'allow', updatedInput: input };
  };
}

export function prompt(job: ImplementJob): string {
  return `Feature ${job.feature}: ${job.title}${job.issue ? ` (issue ${job.issue})` : ''}

Why: ${job.why || '(not given)'}
What: ${job.what || '(not given)'}

# Specs, floor by floor

${job.specs || '(no specs written)'}

# Decisions (DRs for this feature, ADRs for every feature)

${job.decisions || '(none)'}

# Scenarios

${job.scenarios || '(none)'}
`;
}

export function systemPrompt(job: ImplementJob): string {
  return `You are the Implementer of speculOS. A room of people specified a feature top down, floor by floor; you build it on the Code floor.

You work in ${job.workdir}, a git worktree on branch ${job.branch}. Nobody else works here.

- Read CLAUDE.md, AGENTS.md and the README first and follow their conventions and style.
- First split the work into 3 to 6 parts with TodoWrite and keep the list up to date: the room watches it.
- Implement what the specs and decisions say, nothing more. The ADRs are house rules: never break one. If something is unclear, choose the simplest reading and say so.
- Keep the change small and focused. Add or adjust tests where the repository has them.
- Run the checks and tests that cover what you changed. Do not install packages; if node_modules is missing, say which checks you could not run.
- Commit with a clear message: \`git add <the files you changed>\` (by name), then \`git commit -m "<title>" -m "<body: what and why, Feature ${job.feature}>"\`. One or a few commits.
- Do not push, do not use gh, do not touch the network: the server opens the draft pull request.

End with at most four lines: what you changed, the checks you ran, anything the room has to decide, and a last line exactly \`TESTS: passed\`, \`TESTS: failed\` or \`TESTS: not run\`.`;
}

function brief(input: Record<string, unknown>): string {
  const v = ['command', 'file_path', 'pattern', 'path', 'description'].map((k) => input[k]).find((x) => typeof x === 'string');
  return String(v ?? '').slice(0, 120);
}

export function testsPassed(summary: string): boolean | null {
  const m = /TESTS:\s*(passed|failed|not run)/i.exec(summary);
  if (!m) return null;
  const v = m[1].toLowerCase();
  return v === 'passed' ? true : v === 'failed' ? false : null;
}

/** Runs one implement job; every event goes to `emit`. */
export async function runImplement(job: ImplementJob, emit: (e: JobEvent) => void, signal: AbortSignal): Promise<void> {
  const started = Date.now();
  const root = realpathSync(job.workdir);
  const abort = new AbortController();
  signal.addEventListener('abort', () => abort.abort());
  let summary = '';
  let error: string | undefined;
  let ok = false;
  let tokens = { prompt: 0, completion: 0 };
  let costUsd = 0;
  try {
    for await (const m of query({
      prompt: prompt(job),
      options: {
        cwd: root,
        model: job.model ?? defaultModel,
        systemPrompt: systemPrompt(job),
        // None of your own settings: the permissions here are the job's own.
        settingSources: [],
        permissionMode: 'default',
        canUseTool: permissions(root),
        disallowedTools: ['WebFetch', 'WebSearch'],
        abortController: abort,
        env: { ...process.env, GIT_TERMINAL_PROMPT: '0' },
      },
    })) {
      if (m.type === 'assistant') {
        for (const c of m.message.content) {
          if (c.type === 'text' && c.text.trim()) emit({ type: 'text', text: c.text.trim() });
          if (c.type === 'tool_use') {
            const input = (c.input ?? {}) as Record<string, unknown>;
            if (c.name === 'TodoWrite') emit({ type: 'todos', todos: input.todos });
            else emit({ type: 'step', text: `${c.name} ${brief(input)}`.trim() });
          }
        }
      } else if (m.type === 'result') {
        const u = m.usage;
        // Cached input counts too: most of a long run's input is read from the cache.
        tokens = {
          prompt: (u.input_tokens ?? 0) + (u.cache_creation_input_tokens ?? 0) + (u.cache_read_input_tokens ?? 0),
          completion: u.output_tokens ?? 0,
        };
        costUsd = m.total_cost_usd ?? 0;
        if (m.subtype === 'success' && !m.is_error) {
          summary = m.result.trim();
          ok = true;
        } else {
          error = 'result' in m && typeof m.result === 'string' ? m.result : m.subtype;
        }
      }
    }
  } catch (e) {
    error = e instanceof Error ? e.message : String(e);
  }
  const commits = git(root, ['log', '--format=%h %s', `${job.base}..HEAD`]).split('\n').filter(Boolean);
  const diffStat = git(root, ['diff', '--stat', `${job.base}..HEAD`]);
  if (ok && commits.length === 0) {
    ok = false;
    error = 'the agent finished without a commit';
  }
  emit({
    type: 'done',
    ok,
    summary,
    testsPassed: testsPassed(summary),
    commits,
    diffStat,
    ms: Date.now() - started,
    tokens,
    costUsd,
    model: job.model ?? defaultModel,
    ...(error ? { error } : {}),
  });
}

/** The HTTP side: validates the job and streams its events as JSON lines. */
export async function handleImplement(req: Request): Promise<Response> {
  // Only local processes (the speculOS server) start jobs, never a browser.
  if (req.headers.get('origin')) return new Response('jobs are not for browsers', { status: 403 });
  let job: ImplementJob;
  try {
    job = (await req.json()) as ImplementJob;
  } catch {
    return new Response('expected a JSON job', { status: 400 });
  }
  const bad = typeof job.workdir === 'string' ? checkWorkdir(job.workdir) : 'workdir is required';
  if (bad || !job.base || !job.branch) return new Response(bad ?? 'base and branch are required', { status: 400 });
  const encoder = new TextEncoder();
  const stream = new ReadableStream<Uint8Array>({
    async start(controller) {
      const emit = (e: JobEvent) => {
        try {
          controller.enqueue(encoder.encode(`${JSON.stringify(e)}\n`));
        } catch {
          // The server went away; the job still finishes its commit.
        }
      };
      console.log(`implement: feature ${job.feature} in ${job.workdir}${job.dryRun ? ' (dry run)' : ''}`);
      await runImplement(job, emit, req.signal);
      console.log(`implement: feature ${job.feature} done`);
      controller.close();
    },
  });
  return new Response(stream, { headers: { 'content-type': 'application/x-ndjson', 'cache-control': 'no-cache' } });
}
