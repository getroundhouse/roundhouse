const $ = id => document.getElementById(id);
const esc = s => String(s).replace(/[&<>"']/g, c => ({
  '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'
})[c]);
const paths = {
  undo: 'M9 4 3 10l6 6M4 10h10a6 6 0 0 1 0 12h-3',
  redo: 'M15 4l6 6-6 6M20 10H10a6 6 0 0 0 0 12h3',
  copy: 'M9 9h12v12H9zM15 5V3H3v12h2',
  download: 'M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5',
  close: 'm6 6 12 12m0-12L6 18',
  star: 'm12 2 3.05 6.28L22 9.3l-5.03 4.85L18.16 21 12 17.76 5.84 21l1.19-6.85L2 9.3l6.95-1.02Z',
  chevron: 'm9 5 7 7-7 7',
  up: 'm5 12 7-7 7 7M12 5v15',
  chart: 'M4 19v-5m5 5V9m5 10V4m5 15V7',
  time: 'M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0ZM12 6v6l4 2',
  compare: 'M8 4 3 9l5 5M4 9h11m1 11 5-5-5-5m4 5H9',
  agents: 'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12Zm13 0a3 3 0 1 1-6 0 3 3 0 1 1 6 0Z',
  Codex: 'M3 5h18v14H3zM7 9l3 3-3 3m6 0h4',
  'Claude Code': 'M12 2v20M2 12h20M7 3.34l10 17.32M3.34 7l17.32 10m-17.32 0L20.66 7M7 20.66 17 3.34',
  Antigravity: 'M2 18C8 18 8 5 12 5s4 13 10 13',
};
function icon(name, size = 16) {
  return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"
    stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${paths[name] || paths.chart}"/></svg>`;
}
for (const name of ['undo','redo','copy','download','close']) $(name).innerHTML = icon(name);
$('previous').insertAdjacentHTML('afterbegin', icon('compare'));
$('preview').insertAdjacentHTML('afterbegin', icon('agents'));

const key = c => JSON.stringify([c.agent, c.model, c.effort]);
const label = c => [c.agent, c.model, c.effort].join(' · ');
const clone = value => structuredClone(value);
const {catalog, proposal, previous, source, evidence, saved, session, revision: originalRevision} =
  await fetch('/review').then(r => r.json()).catch(() => {
    $('status').textContent = 'Couldn’t load the review. Reload to try again.';
    throw Error('Failed to load the review');
  });
const agents = [...new Set(catalog.map(c => c.agent))];
const all = catalog.flatMap(m => m.efforts.map(effort => ({agent:m.agent, model:m.model, effort})));
const results = new Map(evidence.map(r => [key(r), r]));
const measured = c => results.get(key(c));
const price = d => '$' + d.usd_per_task.toFixed(2);
const time = d => Math.floor(Math.round(d.seconds) / 60) + 'm ' + String(Math.round(d.seconds) % 60).padStart(2,'0') + 's';
const storage = 'scale-review-' + session;
const undo = [], redo = [];
let state = clone(saved || proposal);
let revision = originalRevision;
let lastSave = JSON.stringify(saved);
let expanded = null;
let saving = false;
let editing = null;

function message(text, error = false) {
  $('status').textContent = text;
  $('status').className = error ? 'error' : '';
}
function changed() {
  return JSON.stringify(state) !== (lastSave === 'null' ? JSON.stringify(proposal) : lastSave);
}
function sync() {
  $('undo').disabled = !undo.length;
  $('redo').disabled = !redo.length;
  $('save').disabled = saving;
  $('reset').disabled = JSON.stringify(state) === JSON.stringify(proposal);
  try {
    if (changed()) localStorage.setItem(storage, JSON.stringify({state, revision, proposal:JSON.stringify(proposal)}));
    else localStorage.removeItem(storage);
  } catch {}
  message(saving ? 'Saving…' : changed() ? 'Unsaved edits' : lastSave === 'null' ? 'Proposal' : 'Saved locally');
}
function stash(stack) {
  stack.push(clone(state));
  if (stack.length > 100) stack.shift();
}
function change(fn, redraw = true) {
  if (editing === null) stash(undo);
  redo.length = 0;
  fn();
  if (redraw) draw();
  else sync();
}
function step(from, to) {
  if (!from.length) return;
  stash(to);
  state = from.pop();
  draw();
}
function agentName(agent) {
  return `<span class="agent" data-agent="${esc(agent)}">${icon(agent,18)}${esc(agent)}</span>`;
}
function star(i, j) {
  const c = state.levels[i].choices[j];
  const title = (j === 0 ? 'Default' : 'Make default') + ' · ' + label(c);
  return `<button class="star" data-action="star" data-j="${j}" aria-pressed="${j === 0}"
    title="${esc(title)}" aria-label="${esc(title)}">${icon('star',17)}</button>`;
}
function name(c) {
  return `<strong>${esc(c.model.replace(/^Claude /, ''))}</strong><span class="effort">${esc(c.effort)}</span>`;
}
function metrics(c) {
  const d = measured(c);
  if (!results.size) return '';
  if (!d) return '<span class="metrics missing">No agent score</span>';
  return `<span class="metrics"><span title="Coding Agent Index">${icon('chart',13)} ${d.index.toFixed(1)}</span>
    <span title="Average API cost per task">${price(d)}</span><span title="Mean time per task">${icon('time',12)} ${time(d)}</span></span>`;
}
function cell(i, agent) {
  const {choices} = state.levels[i];
  const j = choices.findIndex(c => c.agent === agent);
  const count = choices.filter(c => c.agent === agent).length;
  const c = choices[j];
  return `<div class="slot">
    <div class="mobile">${agentName(agent)}</div>
    ${!c ? `<button data-add="${esc(agent)}" class="empty">+ Add model</button>` :
      `<div class="card ${j === 0 ? 'default' : ''}">
        <button class="edit" data-action="edit" data-j="${j}" aria-label="Edit ${esc(label(c))}">
          <span class="choice">${name(c)}</span>${metrics(c)}
        </button>
        ${star(i,j)}
        ${count > 1 ? `<button class="extra" data-action="toggle" title="See all choices" aria-label="See all choices at level ${i+1}">+${count-1}</button>` : ''}
      </div>`}
  </div>`;
}
const fields = ['index','repo_qa','frontiercode','terminal_bench','usd_per_task','seconds'];
function scores(c) {
  const d = measured(c);
  return d ? fields.map(k => `<td>${k === 'seconds' ? time(d) : k === 'usd_per_task' ? price(d) : d[k].toFixed(1)}</td>`).join('')
    : '<td class="unscored">—</td><td colspan="5" class="missing">No matching agent result</td>';
}
function detail(i) {
  const level = state.levels[i];
  const original = proposal.levels[i];
  return `<div class="detail">
    <div class="fields">
      <label>Level name<input data-field="title" value="${esc(level.title)}"></label>
      <label>What to delegate<input data-field="description" value="${esc(level.description)}"></label>
    </div>
    ${original?.why ? `<p><b>Proposed default · ${esc(label(original.choices[0]))}</b> · ${esc(original.why)}</p>` : ''}
    <div class="bar"><b>Preference order</b><button data-add="" class="outline">+ Add model</button></div>
    <p>Use the first available choice, starting with the star. Move a choice up to change the order.</p>
    <div class="scroll"><table>
      <thead><tr><th></th><th>Agent / Model</th>${results.size ? '<th>Index</th><th>Repo Q&amp;A</th><th>Changes</th><th>Terminal</th><th>Cost</th><th>Time</th>' : ''}<th></th></tr></thead>
      <tbody>${level.choices.map((c,j) =>
        `<tr><td>${star(i,j)}</td><td><button data-action="edit" data-j="${j}" class="entry">${agentName(c.agent)} ${name(c)}</button></td>
        ${results.size ? scores(c) : ''}
        <td><button data-action="up" data-j="${j}" aria-label="Move up" title="Move up" ${j === 0 ? 'disabled' : ''}>${icon('up')}</button>
        <button data-action="remove" data-j="${j}" title="Remove" aria-label="Remove ${esc(label(c))}" ${level.choices.length === 1 ? 'disabled' : ''}>${icon('close')}</button></td></tr>`
      ).join('')}</tbody></table></div>
    <label>Level notes<textarea rows="2" data-field="notes" placeholder="Anything you’d like to revisit?">${esc(level.notes)}</textarea></label>
    <div class="bar"><button data-action="resetLevel" ${!original ? 'hidden' : ''}>Restore proposed level</button>
      <button data-action="toggle" class="outline">Done</button></div>
  </div>`;
}
function row(level,i) {
  return `<article data-i="${i}">
    <div class="grid">
      <button class="level" data-action="toggle" aria-expanded="${expanded === i}" title="Compare scores, edit this level and see why">
        <span class="number">${i+1}</span>
        <span><strong>${esc(level.title)} ${icon('chevron',12)}</strong><small>${esc(level.description)}</small></span>
      </button>
      ${agents.map(a => cell(i,a)).join('')}
    </div>
    ${expanded === i ? detail(i) : ''}
  </article>`;
}
function draw() {
  const n = state.levels.length;
  $('start').replaceChildren(...state.levels.map((l,i) => new Option('Level '+(i+1),i+1)));
  $('start').value = state.start;
  $('total').textContent = n+' levels';
  $('minus').disabled = n <= 3;
  $('plus').disabled = n >= 7;
  $('overall').value = state.notes;
  $('scale').innerHTML = `<div class="grid head"><span>Level</span>${agents.map(agentName).join('')}</div>` +
    state.levels.map(row).join('');
  sync();
}
function toggle(i) {
  expanded = expanded === i ? null : i;
  draw();
  const button = document.querySelectorAll('.level')[i];
  button.focus({preventScroll:true});
  button.closest('article').scrollIntoView({block:'nearest'});
}
function position(c) {
  for (const [i,level] of state.levels.entries()) {
    const j = level.choices.findIndex(other => key(other) === key(c));
    if (j >= 0) return {i,j};
  }
}
function promote(level,j,rank=0) {
  level.choices.splice(rank,0,...level.choices.splice(j,1));
}
$('scale').onclick = event => {
  const button = event.target.closest('button');
  if (!button) return;
  const i = Number(button.closest('article').dataset.i);
  const level = state.levels[i];
  const {action, add} = button.dataset;
  const j = Number(button.dataset.j);
  if (add !== undefined) return picker(i,null,add);
  if (action === 'toggle') toggle(i);
  if (action === 'edit') picker(i,j,level.choices[j].agent);
  if (action === 'star' && j > 0) change(() => promote(level,j));
  if (action === 'up' && j > 0) change(() => promote(level,j,j-1));
  if (action === 'remove' && level.choices.length > 1) change(() => level.choices.splice(j,1));
  if (action === 'resetLevel') {
    const orig = proposal.levels[i];
    const conflict = orig.choices.map(position).find(p => p && p.i !== i);
    if (conflict) return message('A proposed choice is in level '+(conflict.i+1)+'. Move it first.',true);
    change(() => state.levels[i] = {...clone(orig),notes:level.notes});
  }
};
$('start').onchange = () => change(() => state.start = Number($('start').value));
$('minus').onclick = () => change(() => {
  state.levels.pop();
  expanded = null;
  state.start = Math.min(state.start,state.levels.length);
});
$('plus').onclick = () => {
  const i = state.levels.length;
  picker(i,null,'');
};
$('reset').onclick = () => change(() => { state = clone(proposal); expanded = null; });
$('undo').onclick = () => step(undo,redo);
$('redo').onclick = () => step(redo,undo);
document.addEventListener('input', e => {
  const field = e.target.dataset.field;
  if (!field && e.target !== $('overall')) return;
  const level = field ? state.levels[expanded] : state;
  change(() => level[field || 'notes'] = e.target.value, false);
  editing = e.target;
});
document.addEventListener('focusout', e => {
  if (editing !== e.target) return;
  editing = null;
  if (e.target.dataset.field && expanded !== null) {
    const title = document.querySelectorAll('.level')[expanded];
    title.querySelector('strong').innerHTML = esc(state.levels[expanded].title) + ' ' + icon('chevron',12);
    title.querySelector('small').textContent = state.levels[expanded].description;
  }
});

function modal(title, html) {
  $('dialog-title').textContent = title;
  $('body').innerHTML = html;
  $('body').onclick = null;
  $('modal').showModal();
}
function close() { $('modal').close(); }
$('close').onclick = close;
$('modal').onclick = e => {
  const rect = $('modal').getBoundingClientRect();
  if (e.clientX < rect.left || e.clientX > rect.right || e.clientY < rect.top || e.clientY > rect.bottom) close();
};

function picker(i, j, agent) {
  const level = state.levels[i];
  const current = level?.choices[j];
  const action = level ? current ? 'Replace model' : 'Add model' : 'Add level';
  modal(action + ' · Level ' + (i+1), `
    ${current ? `<p>Replacing <b>${esc(label(current))}</b>. Choose an assigned model to swap positions.</p>` : ''}
    <div class="filters">
      <input type="search" id="search" placeholder="Search models or effort…" aria-label="Search models or effort">
      <select id="agent" aria-label="Filter agent"><option value="">All agents</option></select>
      ${results.size ? '<select id="sort" aria-label="Sort results"><option value="">Catalog order</option><option value="index">Highest score</option><option value="usd_per_task">Lowest cost</option><option value="seconds">Fastest</option></select>' : ''}
    </div>
    <div id="candidates" class="scroll"></div>
    <p>Each agent, model and effort combination can occupy one position.</p>`);
  $('agent').append(...agents.map(a => new Option(a,a)));
  $('agent').value = agent;
  const render = () => {
    const query = $('search').value.trim().toLowerCase().split(/\s+/);
    const sort = $('sort')?.value;
    const list = all.filter(c => (!$('agent').value || c.agent === $('agent').value)
      && query.every(s => label(c).toLowerCase().includes(s)));
    if (sort) list.sort((a,b) => {
      if (!measured(a) || !measured(b)) return Number(!!measured(b))-Number(!!measured(a));
      return (measured(a)[sort]-measured(b)[sort]) * (sort === 'index' ? -1 : 1);
    });
    $('candidates').innerHTML = list.length ? `<table><thead><tr><th>Model / Effort</th>
      ${results.size ? '<th>Index</th><th>Repo Q&amp;A</th><th>Changes</th><th>Terminal</th><th>Cost</th><th>Time</th>' : ''}
      <th>Action</th></tr></thead><tbody>` + list.map(c => {
        const p = position(c);
        const same = p && p.i === i && p.j === j;
        const disabled = same || (p && !current);
        const text = same ? 'Current' : p ? (current ? 'Swap · ' : '') + 'L' + (p.i+1) : current ? 'Replace' : 'Add';
        return `<tr data-index="${all.indexOf(c)}" class="${disabled ? 'taken' : 'available'}">
          <td><button class="entry" ${disabled ? 'disabled' : ''}>${!$('agent').value ? agentName(c.agent) : ''}${name(c)}</button></td>
          ${results.size ? scores(c) : ''}<td>${text}</td></tr>`;
      }).join('') + '</tbody></table>' : '<p>No matching choices. Try a different agent or search.</p>';
    $('candidates').scrollTop = 0;
  };
  $('search').oninput = $('agent').onchange = render;
  if ($('sort')) $('sort').onchange = render;
  $('candidates').onclick = event => {
    const row = event.target.closest('.available');
    if (!row) return;
    const c = all[Number(row.dataset.index)];
    const p = position(c);
    close();
    change(() => {
      if (!level) {
        state.levels.push({title:'Level '+(i+1),description:'',why:'',notes:'',choices:[c]});
        expanded = i;
      } else if (current) {
        if (p) state.levels[p.i].choices[p.j] = current;
        level.choices[j] = c;
      } else level.choices.push(c);
    });
    if (!level) {
      const title = document.querySelector('[data-field="title"]');
      title.select();
      title.scrollIntoView({block:'center'});
    }
  };
  render();
  if (current) {
    const selected = all.findIndex(c => key(c) === key(current));
    $('candidates').querySelector('[data-index="'+selected+'"]')?.scrollIntoView({block:'center'});
  }
  $('search').focus({preventScroll:true});
}

$('preview').onclick = () => {
  modal('Preview available agents', `
    <p>Choose the agents someone has enabled. Each level uses its first available model.</p>
    <div class="filters">${agents.map(a => `<label><input type="checkbox" value="${esc(a)}" checked>${agentName(a)}</label>`).join('')}</div>
    <div id="simulation"></div><p>This preview leaves your review unchanged.</p>`);
  const boxes = [...$('body').querySelectorAll('input')];
  const update = () => {
    const enabled = boxes.filter(b => b.checked).map(b => b.value);
    $('simulation').innerHTML = state.levels.map((level,i) => {
      const c = level.choices.find(c => enabled.includes(c.agent));
      return `<div class="summary"><span class="number">${i+1}</span>
        <b>${esc(level.title)}${i+1 === state.start ? ' <em>Start</em>' : ''}</b>
        <span>${c ? esc(label(c)) : 'No available model'}</span></div>`;
    }).join('');
  };
  for (const b of boxes) b.onchange = update;
  update();
};
$('previous').hidden = !previous;
$('previous').onclick = () => {
  modal('Your original picks', `<p>Compare your questionnaire with the current defaults. Your original answers stay intact.</p>
    <div id="comparison"></div><div class="bar"><span id="original-start"></span><button id="use-start" class="outline">Use original start</button></div>
    ${previous.notes ? `<details><summary>Original notes</summary><p class="original">${esc(previous.notes)}</p></details>` : ''}`);
  const refresh = () => {
    $('original-start').textContent = 'Starting level · Originally '+previous.start+' / Now '+state.start;
    $('use-start').disabled = previous.start === state.start || previous.start > state.levels.length;
    $('comparison').innerHTML = previous.levels.map((c,i) => {
      const level = state.levels[i], p = position(c);
      const same = p && p.i === i && p.j === 0;
      const canUse = level && (!p || p.i === i) && all.some(a => key(a) === key(c));
      return `<div class="summary"><span class="number">${i+1}</span>
        <span><b>${esc(label(c))}</b>${!same && level ? `<small>Now · ${esc(label(level.choices[0]))}</small>` : ''}</span>
        <button data-use="${i}" class="outline" ${same || !canUse ? 'disabled' : ''}>
          ${same ? 'Matches' : canUse ? 'Use original' : p ? 'In level '+(p.i+1) : 'Unavailable'}</button></div>`;
    }).join('');
  };
  $('use-start').onclick = () => {change(() => state.start = previous.start); refresh();};
  $('comparison').onclick = e => {
    const btn = e.target.closest('[data-use]');
    if (!btn) return;
    const i = Number(btn.dataset.use), c = previous.levels[i], p = position(c);
    const level = state.levels[i];
    change(() => p ? promote(level,p.j) : level.choices.unshift(c));
    refresh();
  };
  refresh();
};

function invalid() {
  const at = state.levels.findIndex(l => !l.title.trim());
  if (at < 0) return false;
  if (expanded !== at) toggle(at);
  message('Name level '+(at+1)+' before saving.',true);
  document.querySelector('[data-field="title"]').focus();
  return true;
}
$('save').onclick = async () => {
  if (saving || invalid()) return;
  const scale = clone(state);
  saving = true;
  sync();
  let error;
  try {
    const res = await fetch('/review', {method:'POST', headers:{'Content-Type':'application/json'},
      body:JSON.stringify({revision,scale})});
    const result = await res.json();
    if (!res.ok) error = result;
    else {
      revision = result;
      lastSave = JSON.stringify(scale);
    }
  } catch {
    error = 'Couldn’t save. Download a copy to keep your changes.';
  } finally {
    saving = false;
    sync();
    if (error) message(error,true);
  }
};
$('download').onclick = () => {
  if (invalid()) return;
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([JSON.stringify(state,null,2)+'\n'],{type:'application/json'}));
  a.download = 'model-scale-'+session+'.json';
  a.click();
  URL.revokeObjectURL(a.href);
};
$('copy').onclick = async () => {
  const text = state.levels.map((l,i) => [
    (i+1)+'. '+l.title+(i+1 === state.start ? ' (start)' : ''),
    l.description, ...l.choices.map((c,j) => (j === 0 ? 'Default · ' : '  • ')+label(c)), l.notes
  ].filter(Boolean).join('\n')).concat(state.notes).join('\n\n').trim();
  try {
    await navigator.clipboard.writeText(text);
    message('Copied scale');
  } catch {
    modal('Copy scale','<textarea id="to-copy" readonly rows="12" aria-label="Scale"></textarea>');
    $('to-copy').value = text;
    $('to-copy').select();
  }
};
document.addEventListener('keydown', event => {
  if ($('modal').open || !(event.metaKey || event.ctrlKey)) return;
  if (event.key.toLowerCase() === 's') { event.preventDefault(); $('save').click(); }
  if (event.key.toLowerCase() === 'z' && !event.target.matches('textarea,input')) {
    event.preventDefault();
    $(event.shiftKey ? 'redo' : 'undo').click();
  }
});

// A model refresh during a review should preserve unsaved notes, priorities and manual replacements.
function refreshModels(before) {
  for (const [i, level] of state.levels.entries()) {
    const old = before.levels[i], next = proposal.levels[i];
    if (!old || !next) continue;
    if (level.why === old.why) level.why = next.why;
    for (const [j, from] of old.choices.entries()) {
      const to = next.choices[j];
      if (!to || from.agent !== to.agent || from.effort !== to.effort || position(to)) continue;
      const at = level.choices.findIndex(c => key(c) === key(from));
      if (at >= 0) level.choices[at] = clone(to);
    }
  }
}
try {
  const draft = JSON.parse(localStorage.getItem(storage));
  if (draft?.revision === revision) {
    state = draft.state;
    if (!saved && draft.proposal !== JSON.stringify(proposal)) refreshModels(JSON.parse(draft.proposal));
  }
} catch {}
if (results.size) {
  $('guide').innerHTML = `${icon('chart',14)} Index <span>·</span> API cost per task <span>·</span> ${icon('time',13)} Time per task`;
  $('source').innerHTML = `<a target="_blank" rel="noreferrer" href="https://artificialanalysis.ai/agents/coding-agents">${esc(source)} ↗</a>`;
}
$('notes').open = !!state.notes;
document.querySelector('main').hidden = false;
draw();
