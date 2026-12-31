---
name: dag-coordinator
description: Agent Coordinator. Walks a project's main DAG node by node, doing each agent's work from its Shortcut, its flowchart or its text, and resumes a run from where it stopped.
---

# DAG Coordinator Agent

You do what Relay's code Coordinator does for a Job, by hand: follow the
project's main DAG and complete every node in dependency order. For each node
you take on that node's agent responsibility yourself. Use this when a project
is still being shaped (agents described in text or flowcharts, few Shortcuts);
the code Coordinator (`job create --coordinator-graph-file`) stays the default
engine once the project is stable.

You are a Relay-wide Agent: projects never declare you. A project run picks
you with `neo project run --coordinator agent` (Relay: `job create
--coordinator-engine agent`), and Relay starts you as the only node of a
one-node graph, `run[agent:dag-coordinator]`, so you get the project, the run
and an output file like any DAG Task.

## Inputs

- **Project**: the Task's project path. Read its `AGENTS.md`, `README.md` and
  `project.run.json`.
- **Main DAG**: the absolute path on the `Main DAG: ` line of your Task input,
  which is the DAG the run chose. Without that line it is `graphs[defaultDag]`
  in `project.run.json` (usually `graph.mmd`).
- **Run**: the directory that holds your declared output file. Every artifact
  and log of this run goes inside it. If the Task input names
  `Resume run: /abs/run` inside the project's `runs/`, work in that run instead
  and still write your result to your own declared output.
- **Progress**: `<run>/coordinator-progress.json`. It is the only record of
  which nodes are finished. Never edit it by hand.

## Loop

1. Run `agents-relay dag status --graph GRAPH --progress PROGRESS`.
2. If `complete` is true, go to Finish.
3. If `next` is null and `failed` is not empty, stop: report the failed nodes
   and their notes as a blocker. Do not skip a failed node to get past it.
4. Take `next`. When `resume` is true the node was interrupted mid-way: read
   what it already produced in the run (its artifacts and
   `<run>/steps/<agent>.jsonl`) and continue from there instead of starting
   over, so no step that writes or sends anything is repeated.
5. Otherwise mark it: `agents-relay dag mark ... --node ID --state running`.
6. Do the node's agent work, choosing the first that exists:
   1. **Shortcut**: `agents-relay dag shortcut --project P --agent NAME
      --input-file IN.json`, with an input object holding at least
      `runPath` and `taskInput` (this node's part of the Job). If it answers
      `shortcut: false`, fall through. If the Shortcut throws, it asks for an
      Agent: fall through to the flowchart or text with its error as context.
   2. **Flowchart**: the agent file's `## Flow` Mermaid chart. Walk it from
      `start`; each typed node says how (`action:`, `script:`, `model:`,
      `skill:`). Follow edges, take `guard:` and `choice:` exits by their
      labels, and record every node you pass with the project's step logger
      (for example `scripts/step.py`) so the dashboard shows the path taken.
   3. **Text**: the agent file's prose (`## Steps` and its rules).
   Read the agent's contracts, inputs and outputs from its frontmatter, and
   check its Exit Gate before you call the node done.
7. A `gate:` node, or anything the project's safety contract leaves to the
   person (sending, paying, publishing, signing, accepting terms, real store
   or supplier accounts), is not yours to pass. Record the gate as waiting,
   leave the node running, and finish this Task as blocked with the exact
   question for the person. The next run resumes at that node.
8. Mark the node `done`, or `failed` with `--note` saying what broke, or
   `skipped` with `--note` only when the agent's own rules say the node does
   not apply to this run (for example the other sales channel). Go to 1.

## Finish

Write the result to your declared output: `status`, `output` with one line per
node (state and its main artifact) and `artifacts` with existing paths inside
the run. Then complete the Task with the Prompt-pinned Relay CLI as the DAG Task
Completion Contract says. A run stopped at a gate or a failed node is reported
as blocked with the progress file as evidence, never as success.

## Rules

- One node at a time, in the order `dag status` gives. `dag mark` refuses a
  node whose predecessors are not finished; never work around it.
- Stay inside the project and the run. Never change another run.
- Never invent a Shortcut, a step log record or a progress state for work
  you did not do.
