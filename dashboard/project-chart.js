// Project chart: draws a Neo Project's main DAG with each agent's own flowchart
// inside its node, and marks live status (running node, path taken, steps).
//
// One file, no dependencies, usable as a classic <script>, an ES module import
// or from Node tests: it sets globalThis.ProjectChart. The canonical copy lives
// in agents-relay dashboard/project-chart.js; neo apps/projects keeps a byte-
// identical copy. Change both together and run both test suites.
//
// Chart language: a Mermaid flowchart subset. The main DAG binds nodes to
// agents (`n[agent:name]`). An agent chart types each node by its label prefix:
//   action:platform/action  a WebHelm Action        script:path  a project script
//   model: text             a step the model reasons skill:name   a Skill
//   gate: approval | handoff <reason>               a decision by the owner
//   guard: condition        a fact with true/false exits
//   choice: question        a decision with named exits that waits for the owner
//   ([start]) / ([done])    start and end
// Edge labels name exits: `ok -->|approved| send`, loops are allowed in agent
// charts (`ok -->|changes| pick`).
(function (root) {
  'use strict';

  // The last five are Relay workflow graph labels (state:, graph:, effect:, code:, contract:).
  const TYPES = ['agent', 'action', 'script', 'model', 'skill', 'gate', 'guard', 'choice', 'state', 'graph', 'effect', 'code', 'contract'];
  const DECISIONS = new Set(['gate', 'guard', 'choice']);
  const HEADER = /^(?:flowchart|graph)\s+(TD|TB|BT|LR|RL)\b/;
  const SKIP = /^(?:%%|classDef\b|class\b|style\b|linkStyle\b|click\b|subgraph\b|end\b|direction\b|accTitle\b|accDescr\b)/;
  const ARROW = /\s*(-->|-\.->|==>|---|-\.-|===)(?:\|([^|]*)\|)?\s*/g;
  const NODE = /^([A-Za-z_][\w-]*)\s*(\(\[|\[\[|\[\(|\(\(|\[|\(|\{\{|\{|>)?(.*)$/;
  const CLOSE = { '([': '])', '[[': ']]', '[(': ')]', '((': '))', '[': ']', '(': ')', '{{': '}}', '{': '}', '>': ']' };
  const SHAPE = { '([': 'terminal', '((': 'terminal', '{': 'diamond', '{{': 'diamond' };

  /** Type and detail of a node label: "gate: approval" -> {type:'gate', detail:'approval'}. */
  function typeOf(label) {
    const m = /^\s*([a-z]+)\s*:\s*(.*)$/.exec(label);
    if (m && TYPES.includes(m[1])) return { type: m[1], detail: m[2].trim() };
    return { type: null, detail: label.trim() };
  }

  function readNode(text, nodes, problems, line) {
    const m = NODE.exec(text.trim());
    if (!m || !m[1]) { problems.push({ level: 'warn', line, text: `Unreadable node: ${text.trim()}` }); return null; }
    let [, id, open, rest] = m;
    // A trailing :::name gives the node a class, as in Mermaid.
    const tagged = /:::([A-Za-z_][\w-]*)\s*$/.exec(rest);
    if (tagged) rest = rest.slice(0, tagged.index);
    const known = nodes.get(id) || { id, label: id, type: null, detail: id, shape: 'box', order: nodes.size };
    if (open) {
      const close = CLOSE[open], end = rest.lastIndexOf(close);
      if (end < 0) { problems.push({ level: 'warn', line, text: `${id}: bracket not closed` }); return known; }
      const label = rest.slice(0, end).trim().replace(/^"(.*)"$/, '$1');
      const t = typeOf(label);
      Object.assign(known, { label, type: t.type, detail: t.detail, shape: SHAPE[open] || 'box' });
    }
    if (tagged) (known.classes = known.classes || []).push(tagged[1]);
    nodes.set(id, known);
    return known;
  }

  /**
   * Parse a flowchart. kind 'dag' expects agent-bound nodes and no cycles;
   * kind 'agent' expects typed nodes and allows loops; kind 'graph' (Relay
   * workflow graphs, the JEL) checks neither.
   * Returns { kind, direction, nodes:[{id,label,type,detail,shape,classes?,link?}],
   * edges:[{from,to,label,dotted}], problems }. `class a,b name` and `id:::name`
   * give nodes classes; `click id href "target"` gives a node a link.
   */
  function parseFlow(text, kind = 'agent') {
    const nodes = new Map(), edges = [], problems = [], classes = [], links = [];
    let direction = null, front = false;
    String(text == null ? '' : text).split('\n').forEach((raw, i) => {
      const line = i + 1, body = raw.replace(/%%.*$/, '').trim().replace(/;$/, '');
      // Leading YAML frontmatter (--- title/description ---).
      if (!direction && (front || (body === '---' && i === 0))) { if (body === '---' && i > 0) front = false; else front = true; return; }
      if (!body) return;
      const cls = /^class\s+([\w,\s-]+?)\s+([A-Za-z_][\w-]*)$/.exec(body);
      if (cls) { for (const id of cls[1].split(/\s*,\s*/)) classes.push([id, cls[2]]); return; }
      const click = /^click\s+([A-Za-z_][\w-]*)\s+(?:href\s+)?"([^"]+)"/.exec(body);
      if (click) { links.push([click[1], click[2]]); return; }
      if (!direction) {
        const h = HEADER.exec(body);
        if (h) { direction = h[1] === 'TB' ? 'TD' : h[1]; return; }
        problems.push({ level: 'error', line, text: 'The first line must be a flowchart header such as flowchart TD' });
        direction = 'TD';
      }
      if (SKIP.test(body)) return;
      const parts = [], labels = [];
      let last = 0, m;
      ARROW.lastIndex = 0;
      const kinds = [];
      while ((m = ARROW.exec(body))) { parts.push(body.slice(last, m.index)); kinds.push(m[1]); labels.push((m[2] || '').trim()); last = ARROW.lastIndex; }
      parts.push(body.slice(last));
      const groups = parts.map(p => p.split(/\s*&\s*/).map(t => readNode(t, nodes, problems, line)).filter(Boolean));
      for (let g = 1; g < groups.length; g++)
        for (const a of groups[g - 1]) for (const b of groups[g]) edges.push({ from: a.id, to: b.id, label: labels[g - 1] || '', dotted: kinds[g - 1].includes('.') });
    });
    for (const [id, name] of classes) { const n = nodes.get(id); if (n) (n.classes = n.classes || []).push(name); }
    for (const [id, target] of links) { const n = nodes.get(id); if (n) n.link = target; }
    if (!direction) problems.push({ level: 'error', line: null, text: 'The chart is empty' });
    else if (!nodes.size) problems.push({ level: 'error', line: null, text: 'The chart has no nodes' });
    const list = [...nodes.values()];
    if (kind === 'dag') {
      for (const n of list) if (n.type !== 'agent') problems.push({ level: 'warn', line: null, text: `${n.id} is not bound to an agent (write ${n.id}[agent:name])` });
      if (backEdges(list, edges).size) problems.push({ level: 'error', line: null, text: 'The DAG has a cycle' });
    } else if (kind === 'agent') {
      for (const n of list) if (!n.type && n.shape !== 'terminal') problems.push({ level: 'warn', line: null, text: `${n.id} has no type (action:, script:, model:, skill:, gate:, guard:, choice:)` });
      for (const n of list) {
        if (!DECISIONS.has(n.type)) continue;
        const outs = edges.filter(e => e.from === n.id);
        if (n.type !== 'gate' && outs.length && outs.some(e => !e.label)) problems.push({ level: 'warn', line: null, text: `${n.id}: name each exit of a ${n.type} (-->|label|)` });
      }
    }
    return { kind, direction: direction || 'TD', nodes: list.map(({ order, ...n }) => n), edges, problems };
  }

  /** The agent's flowchart from its agent.md: the first mermaid block under a Flow heading, else the first mermaid block. */
  function extractFlow(markdown) {
    const text = String(markdown || '');
    const blocks = [];
    const re = /^```mermaid[^\n]*\n([\s\S]*?)^```/gm;
    let m;
    while ((m = re.exec(text))) {
      const before = text.slice(0, m.index).split('\n').filter(l => /^#{1,6}\s/.test(l)).pop() || '';
      blocks.push({ text: m[1].replace(/\s+$/, '') + '\n', heading: before.replace(/^#+\s*/, '') });
    }
    const flow = blocks.find(b => /^(flow|flowchart|workflow|流程)/i.test(b.heading)) || blocks[0];
    return flow ? flow.text : null;
  }

  // ---------- layout ----------

  function backEdges(nodes, edges) {
    const ids = nodes.map(n => n.id), out = new Map(ids.map(id => [id, []]));
    edges.forEach((e, i) => { if (out.has(e.from) && out.has(e.to)) out.get(e.from).push(i); });
    const state = new Map(), back = new Set();
    const into = new Set(edges.filter(e => e.from !== e.to).map(e => e.to));
    const starts = [...ids.filter(id => !into.has(id)), ...ids];
    const visit = id => {
      state.set(id, 1);
      for (const i of out.get(id)) {
        const to = edges[i].to;
        if (state.get(to) === 1) back.add(i);
        else if (!state.get(to)) visit(to);
      }
      state.set(id, 2);
    };
    for (const id of starts) if (!state.get(id)) visit(id);
    return back;
  }

  const wide = ch => /[\u1100-\uffff]/.test(ch) ? 13 : 7;
  const measure = t => [...String(t)].reduce((n, c) => n + wide(c), 0);
  function cut(t, px) {
    let out = '', w = 0;
    for (const c of String(t)) { w += wide(c); if (w > px) return out + '…'; out += c; }
    return out;
  }

  /**
   * Layered layout of one flow. size(node) -> {w,h}. Returns
   * { w, h, at: Map(id -> {x,y,w,h}), back: Set(edge index) } with coordinates relative to (0,0).
   */
  function layout(flow, size, opts = {}) {
    const gapMain = opts.gapMain || 34, gapCross = opts.gapCross || 22;
    const across = flow.direction === 'LR' || flow.direction === 'RL';
    const back = backEdges(flow.nodes, flow.edges);
    const fwd = flow.edges.filter((e, i) => !back.has(i) && e.from !== e.to);
    const level = new Map(flow.nodes.map(n => [n.id, 0]));
    // Longest path over forward edges (Kahn order).
    const into = new Map(flow.nodes.map(n => [n.id, 0]));
    for (const e of fwd) into.set(e.to, into.get(e.to) + 1);
    let ready = flow.nodes.filter(n => !into.get(n.id)).map(n => n.id);
    while (ready.length) {
      const next = [];
      for (const a of ready) for (const e of fwd) if (e.from === a) {
        level.set(e.to, Math.max(level.get(e.to), level.get(a) + 1));
        into.set(e.to, into.get(e.to) - 1);
        if (!into.get(e.to)) next.push(e.to);
      }
      ready = next;
    }
    const layers = [];
    flow.nodes.forEach((n, i) => { const l = level.get(n.id); (layers[l] = layers[l] || []).push({ id: n.id, order: i }); });
    // Two barycenter passes to reduce crossings.
    const pos = new Map();
    const index = () => layers.forEach(layer => layer && layer.forEach((n, i) => pos.set(n.id, i)));
    index();
    for (let pass = 0; pass < 2; pass++) {
      for (let l = 1; l < layers.length; l++) {
        if (!layers[l]) continue;
        for (const n of layers[l]) {
          const preds = fwd.filter(e => e.to === n.id).map(e => pos.get(e.from));
          n.bary = preds.length ? preds.reduce((a, b) => a + b, 0) / preds.length : pos.get(n.id);
        }
        layers[l].sort((a, b) => a.bary - b.bary || a.order - b.order);
        index();
      }
    }
    const sizes = new Map(flow.nodes.map(n => [n.id, size(n)]));
    const main = s => across ? s.w : s.h, cross = s => across ? s.h : s.w;
    const at = new Map();
    let offset = 0, crossMax = 0;
    const spans = layers.map(layer => (layer || []).reduce((t, n) => t + cross(sizes.get(n.id)), 0) + Math.max(0, (layer || []).length - 1) * gapCross);
    crossMax = Math.max(0, ...spans);
    layers.forEach((layer, l) => {
      if (!layer) return;
      const thick = Math.max(...layer.map(n => main(sizes.get(n.id))));
      let c = (crossMax - spans[l]) / 2;
      for (const n of layer) {
        const s = sizes.get(n.id);
        const m = offset + (thick - main(s)) / 2;
        at.set(n.id, across ? { x: m, y: c, w: s.w, h: s.h } : { x: c, y: m, w: s.w, h: s.h });
        c += cross(s) + gapCross;
      }
      offset += thick + gapMain;
    });
    const loopRoom = back.size || flow.edges.some(e => e.from === e.to) ? 26 : 0;
    const total = Math.max(0, offset - gapMain);
    return { w: (across ? total : crossMax) + (across ? 0 : loopRoom), h: (across ? crossMax : total) + (across ? loopRoom : 0), at, back, across };
  }

  // ---------- status ----------

  const TASK_STATE = {
    SUCCEEDED: 'done', COMPLETED: 'done', RUNNING: 'running', CLAIMED: 'running', LEASED: 'running',
    AWAITING_DECISION: 'waiting', BLOCKED: 'blocked', FAILED: 'failed', CANCELLED: 'skipped',
    QUEUED: 'queued', READY: 'queued', DRAFT: 'pending', PENDING: 'pending',
  };
  const STEP_STATE = { done: 'done', ok: 'done', running: 'running', start: 'running', waiting: 'waiting', failed: 'failed', skipped: 'skipped' };

  /**
   * Status of a Relay Job for the chart. tasks: Relay Tasks (dagNode, state);
   * steps: { dagNodeId or agent name: [ {node, state, exit?, at?} ...] } from runs/<run>/steps/<agent>.jsonl.
   */
  function jobStatus(dag, tasks, steps) {
    const nodes = {}, inner = {};
    for (const t of tasks || []) {
      // Relay stores dagNode as {nodeId, parentTaskId, graphHash, executor}; a bare id is accepted too.
      const id = typeof t.dagNode === 'string' ? t.dagNode : (t.dagNode && t.dagNode.nodeId) || null;
      if (!id) continue;
      const s = TASK_STATE[String(t.state || '').toUpperCase()] || 'pending';
      // A retried node keeps its most advanced state.
      const rank = ['pending', 'queued', 'skipped', 'failed', 'blocked', 'waiting', 'running', 'done'];
      if (!nodes[id] || rank.indexOf(s) > rank.indexOf(nodes[id])) nodes[id] = s;
    }
    for (const n of dag.nodes) {
      const log = (steps && (steps[n.id] || steps[n.detail])) || [];
      if (!log.length) continue;
      const states = {}, path = [];
      for (const r of log) {
        if (!r || typeof r.node !== 'string') continue;
        states[r.node] = STEP_STATE[r.state] || 'done';
        if (path[path.length - 1] !== r.node) path.push(r.node);
      }
      inner[n.id] = { states, path, exits: Object.fromEntries(log.filter(r => r && r.exit).map(r => [r.node, r.exit])) };
    }
    return { nodes, inner };
  }

  const reached = s => s === 'done' || s === 'running' || s === 'waiting' || s === 'failed' || s === 'blocked';

  // ---------- drawing ----------

  /** A tiny element tree: { tag, attrs, children } with toString() and toDom(document). */
  function h(tag, attrs, ...children) {
    return { tag, attrs: attrs || {}, children: children.flat().filter(c => c !== null && c !== undefined && c !== false) };
  }
  const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
  function toString(node) {
    if (typeof node === 'string' || typeof node === 'number') return esc(node);
    const attrs = Object.entries(node.attrs).map(([k, v]) => ` ${k}="${esc(v)}"`).join('');
    return `<${node.tag}${attrs}>${node.children.map(toString).join('')}</${node.tag}>`;
  }
  function toDom(node, doc) {
    if (typeof node === 'string' || typeof node === 'number') return doc.createTextNode(String(node));
    const out = doc.createElementNS('http://www.w3.org/2000/svg', node.tag);
    for (const [k, v] of Object.entries(node.attrs)) out.setAttribute(k, String(v));
    for (const c of node.children) out.append(toDom(c, doc));
    return out;
  }

  const ICON = { action: '⚡', script: '▶', model: '✦', skill: '◆', gate: '✋', guard: '?', choice: '⑂', agent: '', state: '○', graph: '⧉', effect: '↯', code: '‹›', contract: '§' };
  const LEAF_H = 30, PAD = 12, HEAD = 30;

  function leafSize(n) {
    const label = n.type ? n.detail : n.label;
    const w = Math.min(190, Math.max(n.shape === 'terminal' ? 56 : 84, measure(label) + (n.type ? 34 : 22)));
    return { w, h: LEAF_H };
  }

  function arrow(x2, y2, angle, cls) {
    const s = 6;
    const pts = [[x2, y2], [x2 - s * Math.cos(angle - 0.45), y2 - s * Math.sin(angle - 0.45)], [x2 - s * Math.cos(angle + 0.45), y2 - s * Math.sin(angle + 0.45)]];
    return h('polygon', { class: `pc-head ${cls}`, points: pts.map(p => p.map(v => v.toFixed(1)).join(',')).join(' ') });
  }

  /** Edges of one laid-out flow, offset by (ox, oy). taken(edge) marks the path. */
  function drawEdges(flow, lay, ox, oy, taken, prefix) {
    const parts = [];
    flow.edges.forEach((e, i) => {
      const a = lay.at.get(e.from), b = lay.at.get(e.to);
      if (!a || !b) return;
      const cls = `pc-edge${taken(e) ? ' taken' : ''}${e.dotted ? ' dotted' : ''}`;
      let d, x2, y2, angle, lx, ly;
      if (e.from === e.to) {
        const x = ox + a.x + a.w, y = oy + a.y + a.h / 2;
        d = `M${x},${y - 7} C${x + 24},${y - 18} ${x + 24},${y + 18} ${x},${y + 7}`;
        [x2, y2, angle, lx, ly] = [x, y + 7, Math.PI, x + 22, y];
      } else if (lay.back.has(i)) {
        // Return edge: leave and enter on the right (TD) or bottom (LR) side.
        if (lay.across) {
          const x1 = ox + a.x + a.w / 2, y1 = oy + a.y + a.h; x2 = ox + b.x + b.w / 2; y2 = oy + b.y + b.h;
          const yy = Math.max(y1, y2) + 20;
          d = `M${x1},${y1} C${x1},${yy} ${x2},${yy} ${x2},${y2}`; angle = -Math.PI / 2; lx = (x1 + x2) / 2; ly = yy - 2;
        } else {
          const x1 = ox + a.x + a.w, y1 = oy + a.y + a.h / 2; x2 = ox + b.x + b.w; y2 = oy + b.y + b.h / 2;
          const xx = Math.max(x1, x2) + 22;
          d = `M${x1},${y1} C${xx},${y1} ${xx},${y2} ${x2},${y2}`; angle = Math.PI; lx = xx - 2; ly = (y1 + y2) / 2;
        }
      } else if (lay.across) {
        const x1 = ox + a.x + a.w, y1 = oy + a.y + a.h / 2; x2 = ox + b.x; y2 = oy + b.y + b.h / 2;
        const mx = (x1 + x2) / 2;
        d = `M${x1},${y1} C${mx},${y1} ${mx},${y2} ${x2},${y2}`; angle = 0; lx = mx; ly = (y1 + y2) / 2 - 4;
      } else {
        const x1 = ox + a.x + a.w / 2, y1 = oy + a.y + a.h; x2 = ox + b.x + b.w / 2; y2 = oy + b.y;
        const my = (y1 + y2) / 2;
        d = `M${x1},${y1} C${x1},${my} ${x2},${my} ${x2},${y2}`; angle = Math.PI / 2; lx = (x1 + x2) / 2; ly = my;
      }
      const g = h('g', { class: cls, 'data-edge': `${prefix}${e.from}→${e.to}` }, h('path', { d }), arrow(x2, y2, angle, cls));
      if (e.label) g.children.push(h('text', { class: 'pc-edge-label', x: lx.toFixed(1), y: ly.toFixed(1) }, cut(e.label, 70)));
      parts.push(g);
    });
    return parts;
  }

  function drawLeaf(n, box, ox, oy, state, prefix, plain) {
    const x = ox + box.x, y = oy + box.y, { w } = box, hgt = box.h;
    const extra = (n.classes || []).map(c => ` pc-c-${String(c).replace(/[^\w-]/g, '')}`).join('') + (n.link ? ' pc-link' : '');
    const cls = `pc-node pc-t-${n.type || (n.shape === 'terminal' ? 'end' : plain ? 'plain' : 'step')}${state ? ` pc-s-${state}` : ''}${extra}`;
    const label = n.type ? n.detail : n.label;
    let shape;
    if (n.shape === 'terminal') shape = h('rect', { x, y, width: w, height: hgt, rx: hgt / 2 });
    else if (DECISIONS.has(n.type)) {
      const k = 10;
      shape = h('polygon', { points: [[x + k, y], [x + w - k, y], [x + w, y + hgt / 2], [x + w - k, y + hgt], [x + k, y + hgt], [x, y + hgt / 2]].map(p => p.join(',')).join(' ') });
    } else shape = h('rect', { x, y, width: w, height: hgt, rx: 6 });
    const icon = n.type ? ICON[n.type] : '';
    return h('g', { class: cls, 'data-node': prefix + n.id, 'data-type': n.type || '' },
      h('title', {}, `${n.id} · ${n.label}${state ? ` · ${state}` : ''}`), shape,
      icon ? h('text', { class: 'pc-icon', x: x + 9, y: y + hgt / 2 + 4 }, icon) : null,
      h('text', { class: 'pc-label', x: x + (icon ? 24 : w / 2), y: y + hgt / 2 + 4, 'text-anchor': icon ? 'start' : 'middle' }, cut(label, w - (icon ? 30 : 14))));
  }

  /**
   * Compose the whole chart: the DAG with each agent's flow inside its node.
   * agents: { agentName: agent.md text }. Returns a model for render().
   */
  function compose(dagText, agents) {
    const dag = parseFlow(dagText, 'dag');
    const flows = {};
    for (const n of dag.nodes) {
      if (n.type !== 'agent') continue;
      const md = agents && agents[n.detail];
      const text = md === undefined ? null : extractFlow(md);
      const head = String(md || '').split(/^---\s*$/m)[1] || '';
      const field = k => { const m = new RegExp('^' + k + ':\\s*(.+)$', 'm').exec(head); return m ? m[1].trim().replace(/^(['"])(.*)\1$/, '$2') : ''; };
      // title: the stage's display name (for example a Chinese name); the agent name stays its id.
      flows[n.id] = { agent: n.detail, missing: md === undefined, flow: text ? parseFlow(text, 'agent') : null, text, description: field('description'), title: field('title') };
    }
    return { dag, flows };
  }

  /**
   * Render a composed model to an element tree. options.status from jobStatus();
   * options.collapsed: Set of DAG node ids to draw without their inner chart;
   * options.only: a DAG node id to draw only that agent's chart.
   */
  function render(model, options = {}) {
    const status = options.status || { nodes: {}, inner: {} };
    const collapsed = options.collapsed || new Set();
    if (options.only) {
      const f = model.flows[options.only];
      if (!f || !f.flow) return h('svg', { class: 'project-chart', width: 240, height: 40, role: 'img' }, h('text', { class: 'pc-empty', x: 8, y: 24 }, 'No flowchart in this agent'));
      return renderFlow(f.flow, status.inner[options.only], options.only + '/');
    }
    const inner = {};
    for (const n of model.dag.nodes) {
      const f = model.flows[n.id];
      if (f && f.flow && !collapsed.has(n.id)) inner[n.id] = { flow: f.flow, lay: layout(f.flow, leafSize, { gapMain: 22, gapCross: 14 }) };
    }
    const tag = n => status.nodes[n.id] ? `${n.id} · ${status.nodes[n.id]}` : n.id;
    const name = n => (model.flows[n.id] && model.flows[n.id].title) || n.detail;
    const sub = n => (model.flows[n.id] && model.flows[n.id].missing) ? 'agent file missing' : tag(n);
    const nodeSize = n => {
      const i = inner[n.id];
      // The stage name sits in the middle: centered over the frame, with the id and state at the right;
      // a folded or plain stage shows the name and, under it, the id and state (or that the agent is missing).
      if (i) return { w: Math.max(170, Math.ceil(measure(name(n)) * 1.15) + 2 * measure(tag(n)) * 0.85 + 48, i.lay.w + PAD * 2), h: i.lay.h + HEAD + PAD };
      return { w: Math.max(150, Math.ceil(measure(name(n)) * 1.15) + 28, measure(sub(n)) * 0.85 + 28), h: 46 };
    };
    const lay = layout(model.dag, nodeSize, { gapMain: 40, gapCross: 26 });
    const M = 8, parts = [];
    const dagTaken = e => reached(status.nodes[e.from]) && status.nodes[e.from] === 'done' && reached(status.nodes[e.to]);
    parts.push(...drawEdges(model.dag, lay, M, M, dagTaken, ''));
    for (const n of model.dag.nodes) {
      const box = lay.at.get(n.id), x = M + box.x, y = M + box.y, s = status.nodes[n.id];
      const f = model.flows[n.id];
      const cls = `pc-group${s ? ` pc-s-${s}` : ''}${f && f.missing ? ' pc-missing' : ''}`;
      const g = h('g', { class: cls, 'data-dag-node': n.id, 'data-agent': n.detail },
        h('title', {}, `${name(n) !== n.detail ? name(n) + ' · ' : ''}${n.id} → agent:${n.detail}${s ? ` · ${s}` : ''}${f && f.missing ? ' · agent file missing' : f && !f.flow ? ` — ${f.description || 'steps in text, no flowchart'}` : f && f.description ? ` — ${f.description}` : ''}`),
        h('rect', { class: 'pc-frame', x, y, width: box.w, height: box.h, rx: 10 }));
      const i = inner[n.id];
      if (i) {
        g.children.push(
          h('text', { class: 'pc-agent', x: x + box.w / 2, y: y + 19, 'text-anchor': 'middle' }, cut(name(n), box.w - 2 * measure(tag(n)) * 0.85 - 40)),
          h('text', { class: 'pc-id', x: x + box.w - 10, y: y + 19, 'text-anchor': 'end' }, tag(n)));
        const ix = x + (box.w - i.lay.w) / 2, iy = y + HEAD;
        const st = status.inner[n.id] || { states: {}, path: [] };
        g.children.push(...drawEdges(i.flow, i.lay, ix, iy, innerTaken(st), n.id + '/'));
        for (const c of i.flow.nodes) g.children.push(drawLeaf(c, i.lay.at.get(c.id), ix, iy, st.states[c.id], n.id + '/'));
      } else {
        g.children.push(
          h('text', { class: 'pc-agent', x: x + box.w / 2, y: y + 20, 'text-anchor': 'middle' }, cut(name(n), box.w - 24)),
          h('text', { class: f && f.missing ? 'pc-note' : 'pc-id', x: x + box.w / 2, y: y + 36, 'text-anchor': 'middle' }, cut(sub(n), box.w - 20)));
      }
      parts.push(g);
    }
    return h('svg', { class: 'project-chart', width: Math.ceil(lay.w + M * 2), height: Math.ceil(lay.h + M * 2), viewBox: `0 0 ${Math.ceil(lay.w + M * 2)} ${Math.ceil(lay.h + M * 2)}`, role: 'img', 'aria-label': `Project chart, ${model.dag.nodes.length} stages` }, ...parts);
  }

  const innerTaken = st => e => {
    const p = st.path || [];
    for (let k = 1; k < p.length; k++) if (p[k - 1] === e.from && p[k] === e.to) return true;
    return false;
  };

  function renderFlow(flow, st, prefix = '') {
    st = st || { states: {}, path: [] };
    const lay = layout(flow, leafSize, { gapMain: 24, gapCross: 16 }), M = 8;
    const parts = [...drawEdges(flow, lay, M, M, innerTaken(st), prefix), ...flow.nodes.map(n => drawLeaf(n, lay.at.get(n.id), M, M, st.states[n.id], prefix, flow.kind === 'graph'))];
    return h('svg', { class: 'project-chart', width: Math.ceil(lay.w + M * 2), height: Math.ceil(lay.h + M * 2), viewBox: `0 0 ${Math.ceil(lay.w + M * 2)} ${Math.ceil(lay.h + M * 2)}`, role: 'img', 'aria-label': `Agent chart, ${flow.nodes.length} steps` }, ...parts);
  }

  /** Plain summary for agents (web MCP tools): stages, their charts, live state, problems. */
  function summary(model, status) {
    status = status || { nodes: {}, inner: {} };
    return {
      stages: model.dag.nodes.map(n => {
        const f = model.flows[n.id] || {};
        const st = status.inner[n.id];
        return {
          id: n.id, agent: n.detail, title: f.title || null, state: status.nodes[n.id] || null,
          next: model.dag.edges.filter(e => e.from === n.id).map(e => e.to),
          chart: f.flow ? {
            steps: f.flow.nodes.map(c => ({ id: c.id, type: c.type, text: c.detail, state: st && st.states[c.id] || null })),
            exits: f.flow.edges.map(e => ({ from: e.from, to: e.to, label: e.label || null })),
            problems: f.flow.problems,
          } : null,
          path: st ? st.path : [],
          missing: !!f.missing,
        };
      }),
      problems: model.dag.problems,
    };
  }

  root.ProjectChart = { TYPES, parseFlow, extractFlow, layout, compose, render, renderFlow, jobStatus, summary, toString, toDom, version: 1 };
})(typeof globalThis !== 'undefined' ? globalThis : this);
