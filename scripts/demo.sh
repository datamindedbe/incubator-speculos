#!/usr/bin/env bash
# Starts SpeculOS on the Knowledge Hub demo workspace (examples/knowledge-hub):
# four floors (Idea, Context, Container, Code), the moderator speaking out loud.
#
#   scripts/demo.sh              # http://127.0.0.1:4321
#   PORT=4351 scripts/demo.sh
#   AGENT_VOICES=1 scripts/demo.sh   # every agent speaks, each with its own voice
#   DRY_RUN=0 scripts/demo.sh        # the Code floor pushes and opens a real draft PR
#   CODE_REPO=~/src/other scripts/demo.sh   # another code repository (a local clone)
#   NO_AGENT=1 scripts/demo.sh       # without the agent service (no chat, no Code floor builds)
#
# The Code floor builds through the agent service (agent/, the Claude Agent
# SDK, with your usual Claude login or ANTHROPIC_API_KEY) in a git worktree
# next to CODE_REPO. With DRY_RUN=1 (the default) it stops at the local commit
# and shows the `gh pr create --draft` command; DRY_RUN=0 pushes the branch and
# opens the draft pull request with your `gh` login.
#
# Keys come from the macOS keychain (never printed):
#   security add-generic-password -a "$USER" -s elevenlabs-api-key -w <key>
#   security add-generic-password -a "$USER" -s openrouter-api-key -w <key>
# Already exported ELEVENLABS_API_KEY / OPENROUTER_API_KEY win over the keychain.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PORT="${PORT:-4321}"
# The demo workspace lives in the private Knowledge Hub repo (branch speculos-demo,
# folder speculos-demo/). Point WORKSPACE at it, or keep a local copy in
# examples/knowledge-hub/speculos (gitignored).
WORKSPACE="${WORKSPACE:-$ROOT/examples/knowledge-hub/speculos}"
if [[ ! -d "$WORKSPACE" ]]; then
  echo "No workspace at $WORKSPACE." >&2
  echo "Get it with: git -C <knowledge-hub clone> worktree add ../kh-speculos-demo speculos-demo" >&2
  echo "then run:    WORKSPACE=<that worktree>/speculos-demo scripts/demo.sh" >&2
  exit 1
fi
BIN="$ROOT/target/release/speculos"
CODE_REPO="${CODE_REPO:-$HOME/Workspace/DataMinded/Knowledge/incubator-knowledge-hub}"
DRY_RUN="${DRY_RUN:-1}"
AGENT_PORT="${AGENT_PORT:-$((PORT + 2))}"

# Build when the binary is missing or older than the sources.
if [[ ! -x "$BIN" ]] || [[ -n "$(find "$ROOT/crates" -name '*.rs' -newer "$BIN" -print -quit)" ]]; then
  echo "building speculos (release)…" >&2
  (cd "$ROOT" && cargo build --release -p speculos >&2)
fi
if [[ ! -f "$ROOT/web/dist/index.html" ]]; then
  echo "building the web app…" >&2
  (cd "$ROOT/web" && { [[ -d node_modules ]] || npm install >&2; } && npm run build >&2)
fi

keychain() { security find-generic-password -s "$1" -w 2>/dev/null || true; }
if [[ -z "${ELEVENLABS_API_KEY:-}" ]]; then ELEVENLABS_API_KEY="$(keychain elevenlabs-api-key)"; fi
if [[ -z "${OPENROUTER_API_KEY:-}" ]]; then OPENROUTER_API_KEY="$(keychain openrouter-api-key)"; fi
export ELEVENLABS_API_KEY OPENROUTER_API_KEY
[[ -n "$ELEVENLABS_API_KEY" ]] || echo "warning: no ElevenLabs key: no voice in, no voice out" >&2
[[ -n "$OPENROUTER_API_KEY" ]] || echo "warning: no OpenRouter key: the moderator and agents stay silent" >&2
[[ -n "$ELEVENLABS_API_KEY" ]] || unset ELEVENLABS_API_KEY
[[ -n "$OPENROUTER_API_KEY" ]] || unset OPENROUTER_API_KEY

args=(--file "$WORKSPACE" serve --port "$PORT" --floors idea,context,container,code --moderator-voice)
[[ -n "${HOST:-}" ]] && args+=(--host "$HOST")
[[ -n "${AGENT_VOICES:-}" ]] && args+=(--agent-voices)
[[ -n "${INTERPRETER:-}" ]] && args+=(--interpreter "$INTERPRETER")
[[ -n "${PAUSE_MS:-}" ]] && args+=(--pause-ms "$PAUSE_MS")

# The agent service: the chat, and the Code floor's builds.
AGENT_PID=""
if [[ -z "${NO_AGENT:-}" ]]; then
  (cd "$ROOT/agent" && { [[ -d node_modules ]] || npm install --no-audit --no-fund >&2; })
  (cd "$ROOT/agent" && SPECULOS_SERVER="http://127.0.0.1:$PORT" SPECULOS_AGENT_PORT="$AGENT_PORT" \
    COPILOTKIT_TELEMETRY_DISABLED=true exec node_modules/.bin/tsx src/server.ts) >&2 &
  AGENT_PID=$!
  trap '[[ -n "$AGENT_PID" ]] && kill "$AGENT_PID" 2>/dev/null' EXIT
  args+=(--agent "http://127.0.0.1:$AGENT_PORT/api/copilotkit")
  if [[ -d "$CODE_REPO/.git" ]]; then
    args+=(--code-repo "$CODE_REPO")
    [[ "$DRY_RUN" == "0" ]] && args+=(--code-dry-run false) || args+=(--code-dry-run true)
    echo "Code floor: $CODE_REPO ($([[ "$DRY_RUN" == "0" ]] && echo "real draft PRs" || echo "dry run"))" >&2
  else
    echo "warning: no git clone at CODE_REPO=$CODE_REPO: the Code floor uses the claude CLI Implementer" >&2
  fi
fi

echo "SpeculOS demo: http://127.0.0.1:$PORT  (workspace: $WORKSPACE)" >&2
cd "$ROOT/examples/knowledge-hub"
"$BIN" "${args[@]}"
