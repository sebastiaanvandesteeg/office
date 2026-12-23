// The settings of an agent and of the office. Both have a menu at the left, and show one part at a time.

import {
  $, $$, ACCESS, CLAUDE_MODELS, DAYS, LOGINS, MARCH, api, attempt, companyOf, confirmed, count, deskOf, folderName, goesOnline, isHex, loadLogin,
  loadModels, make, modelName, models, momentsOf, office, problemText, showDialog, signIn, toast,
} from './base.js';
import { PROVIDERS, accountsFor, connectBox, connectCard } from './git.js';
import { icon } from './icons.js';
import { familyLogo, logoOf } from './logos.js';
import { HAIRS, ITEMS, SHIRTS, SKINS, STYLES } from './people.js';
import { pixels } from './pictures.js';
import { escape } from './text.js';
import { WORLDS, showWorld, worldOf } from './worlds.js';

const choice = (type, name, value, label, about, checked, sign = '') => `<label class="choice"><input type="${type}" name="${name}" ${value ? `value="${value}"` : ''} ${checked ? 'checked' : ''}>${sign}<span>${label}${about ? `<small>${about}</small>` : ''}</span></label>`;
const radio = (name, value, label, about, checked, sign) => choice('radio', name, value, label, about, checked, sign);
const check = (name, label, about, checked, sign) => choice('checkbox', name, '', label, about, checked, sign);
const warning = (text, more = '') => `<p class="warning" ${more}>${icon('warning')}<span>${text}</span></p>`;
/** A line with an icon, a text and a button. */
const action = (sign, title, about, button) => `<div class="action">${icon(sign)}<span><b>${title}</b><small>${about}</small></span>${button}</div>`;

const ENGINES = {
  ollama: ['This computer', 'Ollama. The conversation stays here.'], claude: ['Claude', 'Uses your Claude Code login.'], copilot: ['Copilot', 'Uses your GitHub login.'],
  openai: ['OpenAI', 'Uses your ChatGPT login.'],
};
const engines = (name, value, list = Object.keys(ENGINES)) => `<div class="makers">${list.map((id) => `<label class="choice maker"><input type="radio" name="${name}" value="${id}" ${id === value ? 'checked' : ''}>${logoOf(id)}<span>${ENGINES[id][0]}<small>${ENGINES[id][1]}</small></span></label>`).join('')}</div>`;

/**
 * The menu with the parts of a form. Each part has an id, a name, a picture, a text and its fields.
 * "now" gives the small line in the menu, with the choice that you made there.
 */
function withMenu(form, parts, start) {
  form.classList.add('setup');
  form.noValidate = true;
  form.innerHTML = `<nav class="menu" aria-label="Parts of the settings">${parts.map(({ id, name, picture, group }) => `${group ? `<p class="group">${group}</p>` : ''}
      <button type="button" data-open="${id}"><span class="pixel">${pixels(picture)}</span><span><b>${name}</b><small></small></span></button>`).join('')}</nav>
    <div class="parts">${parts.map(({ id, name, picture, about, fields }) => `<section data-part="${id}" aria-label="${name}" hidden>
      <header><span class="pixel">${pixels(picture)}</span><div><h3>${name}</h3><p>${about}</p></div></header>${fields}</section>`).join('')}</div>
    <footer class="save-bar"><p class="wrong" role="alert"></p><div class="row"></div></footer>`;
  const open = (id) => {
    form.dataset.open = id;
    $$('[data-open]', form).forEach((b) => {
      if (b.dataset.open === id) b.setAttribute('aria-current', 'true');
      else b.removeAttribute('aria-current');
    });
    $$('.parts > section', form).forEach((n) => { n.hidden = n.dataset.part !== id; });
    $('.parts', form).scrollTop = 0;
    form.dispatchEvent(new Event('part'));
  };
  $$('[data-open]', form).forEach((b) => { b.onclick = () => open(b.dataset.open); });
  open(parts.some(({ id }) => id === start) ? start : parts[0].id);
  return {
    open,
    /** Writes your choices in the menu. */
    draw: () => parts.forEach(({ id, now }) => {
      const text = now?.() ?? '';
      const line = $(`.menu [data-open=${id}] small`, form);
      line.textContent = text;
      line.title = text;
    }),
    /** Goes to the first field that is not right, and tells what is wrong. */
    isRight() {
      const wrong = $$('input, textarea, select', form).find((field) => field.name && !field.validity.valid);
      if (!wrong) return true;
      open(wrong.closest('[data-part]').dataset.part);
      wrong.reportValidity();
      return false;
    },
  };
}

function swatches(name, label, colors, value, names = []) {
  const own = isHex(value) && !colors.includes(value);
  const start = own ? escape(value) : colors.find(Boolean);
  return `<fieldset class="field"><legend>${label}</legend><div class="swatches">${colors.map((c, n) => `<label><input type="radio" name="${name}" value="${c}" style="--swatch:${c || `var(--${name}-theme, var(--${name}))`}" aria-label="${names[n] ?? c}" ${c === value || (!value && !n) ? 'checked' : ''}></label>`).join('')}
    <label><input type="radio" name="${name}" value="${start}" data-own style="--swatch:${start}" aria-label="Your own color" ${own ? 'checked' : ''}></label>
    <input type="color" value="${start}" title="Your own color" aria-label="Your own color for: ${label}"></div></fieldset>`;
}

/** Connects each color picker to the "own color" button next to it. */
function wireSwatches(form) {
  for (const picker of $$('input[type=color]', form)) {
    const own = $('[data-own]', picker.closest('.swatches'));
    picker.oninput = () => {
      own.value = picker.value;
      own.style.setProperty('--swatch', picker.value);
      own.checked = true;
      own.dispatchEvent(new Event('input', { bubbles: true }));
    };
  }
}

// Models

/** What is wrong with a local model, if something is. */
function problemOf(name, consequence) {
  if (models.problem) return models.problem;
  const model = models.ollama.find((m) => m.name === name);
  return model && !model.tools ? `This model can talk, but it can't ${consequence}.` : '';
}

function modelsOf(engine) {
  if (engine === 'claude') return CLAUDE_MODELS.map(([id, name]) => ({ id, name, note: '', sign: logoOf('claude') }));
  if (LOGINS[engine]) {
    const list = (models[engine]?.models ?? []).filter(({ id }) => id !== 'auto');
    return [{ id: 'auto', name: 'Automatic', note: engine === 'copilot' ? 'Copilot chooses' : 'The model in your Codex settings', sign: logoOf(engine) },
      ...list.map(({ id, name }) => ({ id, name: name || id, note: '', sign: familyLogo(id, engine) }))];
  }
  return models.ollama.map((m) => ({ id: m.name, name: m.name, note: `${(m.size / 1e9).toFixed(0)} GB${m.tools ? '' : ', no tools'}`, sign: familyLogo(m.name) }));
}

/** Shows the models of an engine. The model that you use stays in the list, also when it is gone. */
function listModels(box, name, engine, chosen) {
  const list = modelsOf(engine);
  const value = chosen || (list[0]?.id ?? '');
  if (value && !list.some(({ id }) => id === value)) {
    list.push({ id: value, name: value, note: engine === 'ollama' && models.ollama.length ? 'Not on this computer' : '', sign: engine === 'ollama' ? familyLogo(value) : logoOf(engine) });
  }
  const scroll = box.scrollTop;
  box.innerHTML = list.map((m) => radio(name, escape(m.id), escape(m.name), escape(m.note), m.id === value, m.sign)).join('') || '<p class="hint">There are no models yet.</p>';
  box.scrollTop = scroll;
}

/** Shows if you are signed in to an engine, and lets you do it. */
function loginBox(engine, change) {
  const { program, name, steps } = LOGINS[engine];
  const box = make(`<div class="login-state" data-login="${engine}" role="status"></div>`);
  let started = false;
  const draw = (state) => {
    if (!state) box.innerHTML = `<div class="note-line">${MARCH}<span>Asks ${program} if you are signed in</span></div>`;
    else if (state.signedIn) box.innerHTML = `<div class="note-line good">${icon('check')}<span>You are signed in to ${name}.</span></div>`;
    else {
      box.innerHTML = `<div class="note-line">${icon(state.installed && !state.problem ? 'key' : 'warning')}<span>${escape(state.problem ?? `You are not signed in to ${name}.`)}</span>
        ${state.installed ? '<button type="button" class="button small" data-do="login">Sign in</button>' : ''}<button type="button" class="button small" data-do="again">Try again</button></div>`;
      $('[data-do=again]', box).onclick = () => load(true);
      const login = $('[data-do=login]', box);
      if (login) login.onclick = async () => {
        box.innerHTML = `<div class="note-line">${MARCH}<span>${steps}</span></div>`;
        const now = await signIn(engine).catch((problem) => ({ installed: true, signedIn: false, models: [], problem: problemText(problem) }));
        draw(now);
        change();
      };
    }
  };
  const load = async (again) => {
    draw(null);
    draw(await loadLogin(engine, again));
    change();
  };
  /** Asks only the first time that you see the box. */
  const show = () => {
    if (!started) load();
    started = true;
  };
  return { box, show };
}

// An agent

const WORDS = { short: 'Short', side: 'Swept', curly: 'Curly', long: 'Long', bun: 'Bun', cap: 'Cap', bald: 'None', plant: 'Plant', mug: 'Mug', books: 'Books', duck: 'Rubber duck', lamp: 'Lamp', none: 'Nothing' };
const KNOWS = 'The new model also gets the conversation until now, with your next message.';
const RIGHTS = {
  read: ['eye', 'Read files', 'No changes and no commands.'],
  ask: ['hand', 'Read files, and ask before each change', 'You approve each change and each command.'],
  edit: ['pencil', 'Read and change files in the project', 'You approve each command.'],
  all: ['unlock', 'Approve everything', 'The agent never asks you. Each change and each command runs at once.'],
};

/** The form with the settings of an agent. "more" is for parts that only an agent in the office has. */
export function deskForm(desk, { save, label, start, more = [], changed = () => {}, hasTalk = () => false }) {
  const { look } = desk;
  const timer = desk.timer ?? { on: false, task: '', when: { kind: 'days', times: ['08:00'] } };
  const minutes = timer.when.minutes ?? 60;
  const unit = [1440, 60, 1].find((size) => minutes % size === 0);
  const select = (name, list, value) => `<select name="${name}">${list.map((v) => `<option value="${v}" ${v === value ? 'selected' : ''}>${WORDS[v]}</option>`).join('')}</select>`;
  const form = make('<form></form>');
  let read;
  const parts = [
    { id: 'profile', group: 'Agent', name: 'Profile', picture: 'person', about: 'The name and the job.', now: () => read().name || 'No name yet', fields: `
      <label class="field"><span>Name</span><input name="name" value="${escape(desk.name)}" maxlength="30" autocomplete="off" required></label>
      <label class="field"><span>Job description</span><textarea name="role" rows="7" placeholder="For example: You review C# code. Look for missing tests.">${escape(desk.role)}</textarea>
        <small>The agent reads this at the start of each conversation.</small></label>` },
    { id: 'look', name: 'Look', picture: 'shirt', about: 'The figure, and the world on the tile.', now: () => WORLDS[read().look.world]?.label ?? 'World fits the work', fields: `
      <div class="look"><div class="scene"></div><div>
        <label class="field"><span>World on the tile</span><select name="world"><option value="">Fits the work</option>${Object.entries(WORLDS).map(([id, { label: text }]) => `<option value="${id}" ${id === look.world ? 'selected' : ''}>${text}</option>`).join('')}</select></label>
        ${swatches('shirt', 'Shirt', SHIRTS, look.shirt)}${swatches('skin', 'Skin', SKINS, look.skin)}${swatches('hair', 'Hair', HAIRS, look.hair)}
        <div class="pair"><label class="field"><span>Hair style</span>${select('hairStyle', STYLES, look.hairStyle)}</label>
        <label class="field"><span>Takes along</span>${select('item', ITEMS, look.item)}</label></div>
        <div class="pair">${check('glasses', 'Glasses', '', look.glasses)}${check('headset', 'Headset', '', look.headset)}</div></div></div>` },
    { id: 'model', group: 'Work', name: 'Model', picture: 'chip', about: 'Who does the work, and where the conversation goes.', now: () => modelName(read()) || 'Choose a model', fields: `
      ${engines('engine', desk.engine)}
      <div data-logins></div>
      <fieldset class="field"><legend>Model</legend><div class="models"></div><small data-about="model"></small></fieldset>
      <div class="field" data-for="ollama">${check('thinking', 'Think before each answer', 'Slower, but better for difficult work.', desk.thinking, icon('thought'))}</div>
      <label class="field" data-for="ollama"><span>Context window (tokens)</span><input name="context" type="number" min="4096" step="1024" value="${Number(desk.context) || 32768}">
        <small>A larger window remembers more, but uses more memory and is slower.</small></label>` },
    { id: 'project', name: 'Project', picture: 'folder', about: 'The folder in which the agent works, and its repository.', now: () => folderName(read().folder) || 'A new folder', fields: `
      <div class="field"><label for="folder-${escape(desk.id ?? 'new')}">Project folder</label><div class="path"><input name="folder" id="folder-${escape(desk.id ?? 'new')}" value="${escape(desk.folder)}" list="folders" autocomplete="off" spellcheck="false" placeholder="Empty: the office makes a new folder">
        <button type="button" class="button" data-do="folder">${icon('folder')}Choose a folder</button></div><datalist id="folders"></datalist></div>
      <div class="field"><b class="label">Git repository</b><div data-repo></div></div>` },
    { id: 'access', name: 'Permissions', picture: 'lock', about: 'What the agent can do without a question.', now: () => ACCESS[read().access], fields: `
      <div class="field">${Object.entries(RIGHTS).map(([id, [sign, name, about]]) => radio('access', id, name, about, desk.access === id, icon(sign))).join('')}</div>
      <p class="warning" data-warn hidden></p>
      <p class="hint" data-for="claude">The permission rules in your own Claude Code settings also apply.</p>` },
    { id: 'tools', name: 'Tools', picture: 'toolbox', about: 'What the agent can use next to the files.',
      now: () => {
        const now = read();
        return [goesOnline(now) && 'Internet', now.engine !== 'ollama' && now.connectors && 'MCP servers', now.notes && 'Notes'].filter(Boolean).join(', ') || 'Files only';
      },
      fields: `
      <div class="field" data-for="ollama">${check('internet', 'Internet', 'Searches the web and opens pages. You approve each step, except with "Approve everything".', desk.internet, icon('globe'))}
        ${warning('This agent can open pages, but it can\'t search yet. Look at "Web search" in the settings of the office.', 'data-search hidden')}</div>
      <div class="field" data-for="claude copilot openai">${check('connectors', 'My MCP servers', '<span data-servers></span> The start is slower.', desk.connectors, icon('plug'))}</div>
      <div class="field">${check('notes', 'Notes to other agents', 'You approve each note before the other agent reads it.', desk.notes, icon('note'))}</div>` },
    { id: 'timer', name: 'Timer', picture: 'clock', about: 'The same task again and again, at the moments that you choose.',
      now: () => {
        const { on, when } = read().timer;
        const ready = when.kind === 'every' ? when.minutes > 0 : when.times.length && when.days.length;
        return !on ? 'Off' : ready ? momentsOf(when) : 'Choose the moments';
      },
      fields: `
      ${check('timer', 'Works on a timer', '', timer.on, icon('timer'))}
      <div class="timer" data-timer hidden>
        <label class="field"><span>Task for each time</span><textarea name="timerTask" rows="3" placeholder="For example: Look at the open issues and write a summary in issues.md">${escape(timer.task)}</textarea></label>
        <div class="pair">${radio('kind', 'days', 'At fixed times', '', timer.when.kind === 'days')}${radio('kind', 'every', 'At an interval', '', timer.when.kind === 'every')}</div>
        <div class="field" data-kind="days"><div class="times"></div>
          <div class="days">${DAYS.map((day, n) => `<label><input type="checkbox" name="day" value="${n}" aria-label="${day}" ${(timer.when.days ?? DAYS.map((_, d) => d)).includes(n) ? 'checked' : ''}><span>${day.slice(0, 2)}</span></label>`).join('')}</div></div>
        <div class="every" data-kind="every"><span>Every</span><input name="count" type="number" min="1" value="${minutes / unit}" aria-label="Number">
          <select name="unit" aria-label="Unit">${[[1, 'minutes'], [60, 'hours'], [1440, 'days']].map(([size, text]) => `<option value="${size}" ${size === unit ? 'selected' : ''}>${text}</option>`).join('')}</select></div>
        ${warning('This agent can ask you a question during the task. The task then waits until you answer.', 'data-asks hidden')}
        <small>With a timer on, the office stays open in the background after you close the window. If you close the office itself or turn the computer off, the agent does a missed task once when the office opens again. "Start with Windows" in the settings of the office does that for you when you sign in.</small></div>` },
    ...more,
  ];
  let account = desk.account ?? '';
  // The menu needs the fields, and the fields come with the menu.
  read = () => {
    const values = new FormData(form);
    const text = (name) => String(values.get(name) ?? '');
    return {
      name: text('name').trim(), role: text('role'), engine: text('engine'), model: text('model'), folder: text('folder').trim(), account,
      access: text('access'), thinking: values.has('thinking'), internet: values.has('internet'), context: Number(text('context')) || 32768,
      connectors: values.has('connectors'), notes: values.has('notes'),
      timer: {
        on: values.has('timer'),
        task: text('timerTask'),
        when: text('kind') === 'every' ? { kind: 'every', minutes: Math.max(0, Math.round(Number(text('count')) * Number(text('unit')))) }
          : { kind: 'days', times: values.getAll('time').filter(Boolean), days: values.getAll('day').map(Number) },
      },
      look: { skin: text('skin'), hair: text('hair'), hairStyle: text('hairStyle'), shirt: text('shirt'), glasses: values.has('glasses'), headset: values.has('headset'), item: text('item'), world: text('world') },
    };
  };
  const menu = withMenu(form, parts, start);

  // Model
  const logins = Object.fromEntries(Object.keys(LOGINS).map((id) => [id, loginBox(id, () => { if (form.engine.value === id) drawModels(); })]));
  $('[data-logins]', form).append(...Object.values(logins).map(({ box }) => box));
  const drawModels = () => {
    const engine = form.engine.value;
    listModels($('.models', form), 'model', engine, $('[name=model]:checked', form)?.closest('.models').dataset.engine === engine ? form.model.value : engine === desk.engine && desk.model);
    $('.models', form).dataset.engine = engine;
    $$('[data-for]', form).forEach((n) => { n.hidden = !n.dataset.for.split(' ').includes(engine); });
    Object.entries(logins).forEach(([id, { box }]) => { box.hidden = engine !== id; });
    logins[engine]?.show();
    $('[data-servers]', form).textContent = `Loads the servers from your ${LOGINS[engine]?.program ?? 'Claude Code'} settings.`;
    aboutModel();
    settle();
  };
  const aboutModel = () => {
    const engine = form.engine.value;
    $('[data-about=model]', form).textContent = [
      engine === 'ollama' ? problemOf(form.model?.value, 'use tools') : `The conversation goes to ${companyOf(engine)}.`,
      engine !== desk.engine && hasTalk() ? KNOWS : '',
    ].filter(Boolean).join(' ');
  };

  // Project
  const repo = $('[data-repo]', form);
  let shownFolder = null;
  const drawRepo = async (again) => {
    const folder = form.folder.value.trim();
    if (!again && folder === shownFolder) return;
    shownFolder = folder;
    const found = folder ? await api('/api/repository', { path: folder }).catch(() => null) : null;
    if (form.folder.value.trim() !== folder) return;
    if (!found) {
      repo.innerHTML = `<p class="hint">${folder ? 'This folder has no Git repository.' : 'Choose a folder first.'}</p>`;
      return;
    }
    if (found.problem) {
      repo.innerHTML = warning(escape(found.problem));
      return;
    }
    const { place, branch, detached, changes } = found;
    repo.replaceChildren(make(`<div class="note-line">${logoOf(place?.provider ?? 'other')}<span><b>${escape(place?.path ?? 'Git repository')}</b>
      <small>${escape([place?.host, detached ? `commit ${branch}` : branch && `branch ${branch}`, changes ? count(changes, 'change') : 'no changes'].filter(Boolean).join(', '))}</small></span></div>`));
    if (!PROVIDERS[place?.provider]) return;
    const fits = accountsFor(place);
    if (!fits.length) {
      repo.append(connectCard(place, () => drawRepo(true)));
      return;
    }
    if (account !== 'off' && !fits.some(({ id }) => id === account)) account = '';
    const chooser = make(`<label class="field"><span>Account for the pipelines</span><select>${fits.map((a, n) => `<option value="${n ? escape(a.id) : ''}">${escape(a.name)} on ${escape(a.host)}</option>`).join('')}<option value="off">No account</option></select></label>`);
    const list = $('select', chooser);
    list.value = account === fits[0].id ? '' : account;
    list.onchange = () => { account = list.value; };
    repo.append(chooser);
  };
  let typing;
  form.folder.oninput = () => {
    clearTimeout(typing);
    typing = setTimeout(async () => {
      drawRepo();
      const found = await api(`/api/folders?path=${encodeURIComponent(form.folder.value)}`, null, 'GET').catch(() => []);
      $('datalist', form).replaceChildren(...found.map((path) => new Option(path, path)));
    }, 200);
  };
  form.folder.onfocus = form.folder.oninput;
  $('[data-do=folder]', form).onclick = async (event) => {
    const button = event.currentTarget;
    button.disabled = true;
    await attempt(async () => {
      const { path } = await api('/api/choose-folder', { path: form.folder.value });
      if (!path) return;
      form.folder.value = path;
      form.folder.dispatchEvent(new Event('input', { bubbles: true }));
    });
    button.disabled = false;
  };

  // Permissions and tools
  const drawWarning = () => {
    const now = read();
    const text = $('[data-warn]', form);
    text.hidden = now.access !== 'all';
    text.innerHTML = `${icon('warning')}<span>Commands can also change or delete files outside the project folder.${now.engine !== 'ollama' && now.connectors ? ' Your MCP servers can change things in other programs.' : ''}${goesOnline(now) ? ' A web page can contain text that tricks the agent, and nobody checks what it does then.' : ''} Choose this only for work that you trust the agent with.</span>`;
  };
  let canSearch;
  const drawInternet = async () => {
    const note = $('[data-search]', form);
    if (goesOnline(read())) canSearch ??= await api('/api/can-search', null, 'GET').catch(() => true);
    note.hidden = !goesOnline(read()) || canSearch;
  };

  // Timer
  const drawTimer = () => {
    const now = read();
    $('[data-timer]', form).hidden = !now.timer.on;
    $$('[data-kind]', form).forEach((n) => { n.hidden = n.dataset.kind !== now.timer.when.kind; });
    $('[data-asks]', form).hidden = !['ask', 'edit'].includes(now.access) && !(now.access === 'read' && goesOnline(now));
  };
  /** The last time stays, because a timer needs one. */
  const drawTimes = () => {
    const buttons = $$('.times span button', form);
    buttons.forEach((b) => { b.hidden = buttons.length < 2; });
  };
  const addButton = make(`<button type="button" class="button small">${icon('plus')}Add a time</button>`);
  const addTime = (value) => {
    const row = make(`<span><input type="time" name="time" value="${escape(value)}" aria-label="Time"><button type="button" class="tool-button" aria-label="Remove this time" title="Remove this time">${icon('close')}</button></span>`);
    $('button', row).onclick = () => {
      row.replaceWith();
      drawTimes();
      draw();
    };
    addButton.before(row);
    drawTimes();
  };
  addButton.onclick = () => {
    addTime('');
    $$('[name=time]', form).at(-1).focus();
  };
  $('.times', form).append(addButton);
  (timer.when.times ?? ['08:00']).forEach(addTime);

  // Look
  const drawLook = () => {
    // A hidden drawing has no size, so it can't be drawn.
    if (form.dataset.open !== 'look' || !form.isConnected) return;
    const now = read();
    showWorld($('.look .scene', form), { world: worldOf({ ...desk, tasks: desk.tasks ?? [], work: desk.work ?? [], ...now }), look: now.look, status: 'busy' });
  };
  wireSwatches(form);

  // The bar at the bottom
  const isNew = !desk.id;
  const row = $('.save-bar .row', form);
  row.innerHTML = isNew ? `<button class="button main">${label}</button><button type="button" class="button" data-do="close">Cancel</button>`
    : `<span>You changed something.</span><button type="button" class="button" data-do="reset">Undo the changes</button><button class="button main">${label}</button>`;
  let base = '';
  let touched = false;
  const isDirty = () => touched && JSON.stringify(read()) !== base;
  /** Until your first change, a list that arrives late is no change. */
  const settle = () => {
    if (!touched) base = JSON.stringify(read());
    draw();
  };
  const draw = () => {
    menu.draw();
    $('.save-bar', form).hidden = !isNew && !isDirty() && !$('.wrong', form).textContent;
    changed(isDirty());
  };

  form.oninput = (event) => {
    if (event.target.closest('.connect')) return;
    touched = true;
    $('.save-bar .wrong', form).textContent = '';
    if (event.target.name === 'engine') drawModels();
    if (event.target.name === 'model') aboutModel();
    drawWarning();
    drawTimer();
    drawInternet();
    if (event.target.closest('.look')) drawLook();
    draw();
  };
  form.onchange = draw;
  form.addEventListener('part', () => requestAnimationFrame(drawLook));
  form.onsubmit = async (event) => {
    event.preventDefault();
    if (!menu.isRight()) return;
    const wrong = $('.save-bar .wrong', form);
    wrong.textContent = '';
    const setup = read();
    try {
      if (await save(setup) === false) return;
      base = JSON.stringify(setup);
    } catch (problem) {
      wrong.textContent = problemText(problem);
    }
    draw();
  };
  drawModels();
  drawWarning();
  drawTimer();
  drawInternet();
  drawRepo();
  requestAnimationFrame(drawLook);
  loadModels().then(() => { if (form.engine.value === 'ollama') drawModels(); });
  return Object.assign(form, { isDirty, openPart: menu.open });
}

export function addDesk(engine, look, ready) {
  const names = ['Robin', 'Sam', 'Noor', 'Kim', 'Alex', 'Jip', 'Charlie', 'Mika', 'Bo', 'Sky', 'Jules', 'Luca'];
  const free = names.filter((name) => !office.desks.some((d) => d.name.toLowerCase() === name.toLowerCase()));
  const desk = { name: free[0] ?? '', role: '', engine, model: '', folder: '', account: '', access: 'ask', thinking: false, internet: false, context: 32768, connectors: false, notes: false, look };
  const form = deskForm(desk, {
    label: 'Add the agent',
    save: async (setup) => {
      const { id } = await api('/api/desks', setup);
      $('#dialog').close();
      ready(id);
    },
  });
  showDialog('Add an agent', form);
  $('#dialog').classList.add('large');
}

/** Your changes that you did not save yet, for when you come back to the page. */
let unsaved = null;

/** The page with the settings of an agent. "talk" goes to the conversation. */
export function drawSetup(id, body, { hasTalk, talk, changed }) {
  const desk = deskOf(id);
  if (unsaved?.id === id && unsaved.form.isDirty()) {
    body.replaceChildren(unsaved.form);
    unsaved.form.openPart(unsaved.form.dataset.open);
    return;
  }
  const start = unsaved?.id === id ? unsaved.form.dataset.open : undefined;
  let wasDirty = false;
  const form = deskForm(desk, {
    label: 'Save',
    start,
    hasTalk,
    changed: (dirty) => {
      if (dirty === wasDirty) return;
      wasDirty = dirty;
      changed();
    },
    save: async (setup) => {
      const now = deskOf(id);
      const moves = setup.folder && setup.folder !== now.folder;
      if (moves && hasTalk() && !await confirmed('Start a new conversation?', 'Another folder needs a new conversation. The old one goes to the archive.', 'Save and start a new one')) return false;
      const company = now.engine === 'ollama' && companyOf(setup.engine);
      if (!moves && company && hasTalk() && !await confirmed(`Give this conversation to ${company}?`, `It stayed on this computer until now. With your next message, it goes to ${company}. To keep it here, start a new conversation first.`, 'Save')) return false;
      await api(`/api/desks/${id}`, setup);
      toast('Saved.');
      return true;
    },
    more: [{ id: 'end', group: 'More', name: 'Conversation', picture: 'chat', about: 'Start again, or remove the agent.', now: () => 'Start again, or remove', fields: `
      ${action('pencil', 'Start a new conversation', `${escape(desk.name)} forgets this conversation. It goes to the archive.`, '<button type="button" class="button" data-do="fresh">Start a new one</button>')}
      ${action('trash', `Remove ${escape(desk.name)}`, 'The conversation goes to the archive. The files in the project folder stay as they are.', '<button type="button" class="button bad" data-do="remove">Remove the agent</button>')}` }],
  });
  unsaved = { id, form };
  $('[data-do=reset]', form).onclick = () => {
    unsaved = null;
    const { open } = form.dataset;
    drawSetup(id, body, { hasTalk, talk, changed });
    changed();
    unsaved.form.openPart(open);
  };
  $('[data-do=fresh]', form).onclick = async () => {
    if (!await confirmed('Start a new conversation?', `${desk.name} forgets this conversation. It goes to the archive.`, 'Start a new one')) return;
    attempt(async () => {
      await api(`/api/desks/${id}/fresh`);
      talk();
    });
  };
  $('[data-do=remove]', form).onclick = async () => {
    if (!await confirmed(`Remove ${desk.name}?`, 'The conversation goes to the archive. The files in the project folder stay as they are.', 'Remove the agent')) return;
    attempt(() => api(`/api/desks/${id}`, {}, 'DELETE'));
  };
  body.replaceChildren(form);
}

/** True when you changed something for this agent and did not save it. */
export const hasUnsaved = (id) => unsaved?.id === id && unsaved.form.isDirty();

// The office

const FLOORS = ['', '#042e56', '#0c3966', '#3d4f54', '#43310f', '#183d23'];
const ACCENTS = ['', '#f1a635', '#e38f59', '#237a33', '#4d636b', '#bd3017'];
const THEMES = [['dark', 'Dark', '#041423 0 22%, #0f1c2a 0 48%, #122130 0'], ['midnight', 'Midnight', '#000 0 22%, #041423 0 48%, #0b1724 0'],
  ['light', 'Light', '#dfebf7 0 22%, #f2f3f5 0 48%, #fff 0'], ['clock', 'By the clock', '#dfebf7 0 50%, #0f1c2a 0']];

/** The settings of the office. "light" shows the colors at once, before you save them. */
export function officeForm({ light, hasTalk, start }) {
  const { settings } = office;
  const keep = [['5m', '5 minutes'], ['15m', '15 minutes'], ['1h', '1 hour'], ['-1m', 'Always']];
  if (!keep.some(([value]) => value === settings.keepAlive)) keep.push([settings.keepAlive, settings.keepAlive]);
  const theme = THEMES.some(([id]) => id === settings.theme) ? settings.theme : 'dark';
  const form = make('<form></form>');
  const now = (name) => form[name]?.value ?? '';
  const menu = withMenu(form, [
    { id: 'office', group: 'Office', name: 'Office', picture: 'house', about: 'The name, and when the office starts and stops.', now: () => [now('officeName'), form.startup.checked && 'starts with Windows'].filter(Boolean).join(', '), fields: `
      <label class="field"><span>Name above the overview</span><input name="officeName" value="${escape(settings.officeName)}" maxlength="40"></label>
      <div class="field">${check('startup', 'Start with Windows', 'The office starts without a window when you sign in, and your timers continue. Without a timer, it stops again.', false, icon('bolt'))}
      <div data-about="startup"></div></div>
      ${action('close', 'Close the office', 'The work of all agents stops. The timers wait until you open the office again.', '<button type="button" class="button bad" data-do="quit">Close the office</button>')}` },
    { id: 'colors', name: 'Appearance', picture: 'sun', about: 'The theme and the colors.', now: () => THEMES.find(([id]) => id === now('theme'))?.[1], fields: `
      <fieldset class="field"><legend>Theme</legend><div class="themes">${THEMES.map(([id, label, look]) => `<label><input type="radio" name="theme" value="${id}" ${id === theme ? 'checked' : ''}><i style="background:linear-gradient(90deg, ${look})"></i>${label}</label>`).join('')}</div></fieldset>
      ${swatches('accent', 'Color of the buttons', ACCENTS, settings.accent, ['Standard', 'Orange', 'Copper', 'Green', 'Gray', 'Red'])}
      ${swatches('floor', 'Background of the overview', FLOORS, settings.floor, ['Standard', 'Dark blue', 'Blue', 'Gray', 'Brown', 'Green'])}
      <p class="hint">For your own colors, fonts and more, change the file custom.css in the folder .office in your user folder.</p>` },
    { id: 'notices', name: 'Notifications', picture: 'bell', about: 'You get them only when the window of the office is not in front.', now: () => [form.notifyQuestions.checked && 'Questions', form.notifyReady.checked && 'Ready'].filter(Boolean).join(', ') || 'Off', fields: `
      <div class="field">${check('notifyQuestions', 'An agent has a question for you', 'You can answer with the buttons in the notification.', settings.notifyQuestions, icon('hand'))}
      ${check('notifyReady', 'An agent is ready', 'You can write an answer in the notification.', settings.notifyReady, icon('check'))}</div>
      <div class="row"><button type="button" class="button small" data-do="notice">Send a test notification</button><small data-noticed role="status"></small></div>` },
    { id: 'accounts', name: 'Accounts', picture: 'key', about: 'Copilot, OpenAI, and the servers with your repositories.', now: () => (office.accounts.length ? count(office.accounts.length, 'account') : 'None yet'), fields: `
      <div class="field"><b class="label">Models</b><div data-logins></div></div>
      <div class="field"><b class="label">Servers with your repositories</b><div data-accounts></div></div>` },
    { id: 'general', group: 'Models', name: 'General chat', picture: 'chat', about: 'It works with your agents, on the overview.', now: () => modelName({ engine: now('generalEngine'), model: now('generalModel') }), fields: `
      <label class="field"><span>Name of the general chat</span><input name="generalName" value="${escape(settings.generalName)}" maxlength="30" autocomplete="off" placeholder="General chat"></label>
      ${engines('generalEngine', settings.generalEngine, ['ollama', 'claude', 'openai'])}
      <div data-general-login></div>
      <fieldset class="field"><legend>Model of the general chat</legend><div class="models"></div><small data-about="general"></small></fieldset>` },
    { id: 'search', name: 'Web search', picture: 'search', about: 'For the local agents that can use the internet.', now: () => (now('search') === 'hook' ? 'Search hook' : 'Ollama'), fields: `
      <div class="pair">${radio('search', 'hook', 'Search hook', 'Your own script. No login.', settings.search === 'hook', icon('terminal'))}
      ${radio('search', 'ollama', 'Ollama', 'Needs a login.', settings.search === 'ollama', logoOf('ollama'))}</div>
      <p class="hint" data-about="search"></p>
      <div class="row"><button type="button" class="button small" data-do="search">Do a test search</button><small data-found role="status"></small></div>` },
    { id: 'programs', name: 'Programs', picture: 'computer', about: 'Where the office finds Ollama, Claude Code, Copilot and Codex.', now: () => 'Ollama, Claude Code, Copilot, Codex', fields: `
      <div class="pair"><label class="field"><span class="with-logo">${logoOf('ollama')}Ollama address</span><input name="ollamaUrl" value="${escape(settings.ollamaUrl)}"></label>
      <label class="field"><span>Keep a local model in memory</span><select name="keepAlive">${keep.map(([value, text]) => `<option value="${escape(value)}" ${value === settings.keepAlive ? 'selected' : ''}>${escape(text)}</option>`).join('')}</select></label></div>
      <label class="field"><span class="with-logo">${logoOf('claude')}Claude Code program</span><input name="claudeCommand" value="${escape(settings.claudeCommand)}"></label>
      <label class="field"><span class="with-logo">${logoOf('copilot')}Copilot program</span><input name="copilotCommand" value="${escape(settings.copilotCommand)}"></label>
      <label class="field"><span class="with-logo">${logoOf('openai')}Codex program, for OpenAI</span><input name="codexCommand" value="${escape(settings.codexCommand)}"></label>` },
  ], start);
  wireSwatches(form);
  const row = $('.save-bar .row', form);
  row.innerHTML = '<button class="button main">Save</button><button type="button" class="button" data-do="close">Cancel</button>';
  const read = () => {
    const { ['provider-choice']: _, ['login-choice']: __, startup: ___, ...values } = Object.fromEntries(new FormData(form));
    return { ...settings, ...values, generalModel: now('generalModel'), notifyQuestions: form.notifyQuestions.checked, notifyReady: form.notifyReady.checked };
  };

  const aboutGeneral = () => {
    const engine = now('generalEngine');
    $('[data-about=general]', form).textContent = [
      engine === 'ollama' ? problemOf(now('generalModel'), 'work with the agents') : `The conversation goes to ${companyOf(engine)}, with the names, job descriptions, folders and timers of your agents.`,
      engine !== settings.generalEngine && hasTalk() ? KNOWS : '',
    ].filter(Boolean).join(' ');
  };
  const general = loginBox('openai', () => { if (now('generalEngine') === 'openai') drawModels(); });
  $('[data-general-login]', form).append(general.box);
  const drawModels = () => {
    const engine = now('generalEngine');
    const list = $('.models', form);
    const chosen = list.dataset.engine === engine && now('generalModel');
    listModels(list, 'generalModel', engine, chosen || (engine === settings.generalEngine && settings.generalModel));
    list.dataset.engine = engine;
    general.box.hidden = engine !== 'openai';
    if (engine === 'openai' && form.dataset.open === 'general') general.show();
    aboutGeneral();
    menu.draw();
  };
  const aboutSearch = () => {
    $('[data-about=search]', form).innerHTML = now('search') === 'hook'
      ? 'The hook is the file <code>search.ps1</code> in the folder .office in your user folder. At the start, it uses Parallel: the search words go to search.parallel.ai, and Parallel can use them to train its models.'
      : 'Run <code>ollama signin</code> once in a terminal. The search words go to ollama.com.';
    $('[data-found]', form).textContent = '';
  };

  const logins = Object.keys(LOGINS).map((id) => loginBox(id, () => {}));
  $('[data-logins]', form).append(...logins.map(({ box }) => box));
  const drawAccounts = () => {
    const box = $('[data-accounts]', form);
    const add = make(`<button type="button" class="button small">${icon('plus')}Connect an account</button>`);
    add.onclick = () => {
      const fields = connectBox({ done: drawAccounts, cancel: drawAccounts });
      add.replaceWith(fields);
    };
    box.replaceChildren(...office.accounts.map((account) => {
      const line = make(`<div class="note-line">${logoOf(account.provider)}<span><b>${escape(account.name)}</b><small>${escape(account.host)}, ${account.token ? 'with an access token' : 'with the login of Git'}</small></span><button type="button" class="button small">Disconnect</button></div>`);
      $('button', line).onclick = () => attempt(async () => {
        await api(`/api/accounts/${account.id}`, {}, 'DELETE');
        office.accounts = office.accounts.filter(({ id }) => id !== account.id);
        drawAccounts();
      });
      return line;
    }), add);
    menu.draw();
  };
  const openPart = () => {
    if (form.dataset.open === 'accounts') logins.forEach(({ show }) => show());
    if (form.dataset.open === 'general') drawModels();
  };
  form.addEventListener('part', openPart);

  // Windows keeps this choice, so it is not one of the settings.
  let startup = null;
  form.startup.disabled = true;
  const drawStartup = () => {
    $('[data-about=startup]', form).innerHTML = startup?.blocked && form.startup.checked
      ? warning('You turned the office off in Windows. Open the settings of Windows, go to Apps, Startup, and turn it on there.') : '';
    menu.draw();
  };
  attempt(async () => {
    startup = await api('/api/startup', null, 'GET');
    form.startup.checked = startup.on;
    form.startup.disabled = false;
    drawStartup();
  });

  aboutSearch();
  drawModels();
  drawAccounts();
  openPart();
  loadModels().then(drawModels);
  // Show the colors at once. Cancel puts the old ones back.
  let saved = false;
  form.oninput = (event) => {
    if (!event.target.name || event.target.name.endsWith('-choice')) return;
    if (event.target.name === 'generalEngine') drawModels();
    if (event.target.name === 'generalModel') aboutGeneral();
    if (event.target.name === 'search') aboutSearch();
    if (event.target.name === 'startup') drawStartup();
    office.settings = read();
    light();
    menu.draw();
  };
  $('#dialog').addEventListener('close', () => {
    if (saved) return;
    office.settings = settings;
    light();
  }, { once: true });
  form.onsubmit = async (event) => {
    event.preventDefault();
    if (!menu.isRight()) return;
    try {
      if (startup && startup.on !== form.startup.checked) startup = await api('/api/startup', { on: form.startup.checked });
      await api('/api/settings', read());
      saved = true;
      $('#dialog').close();
    } catch (problem) {
      $('.save-bar .wrong', form).textContent = problemText(problem);
    }
  };
  $('[data-do=search]', form).onclick = async (event) => {
    const button = event.currentTarget;
    const found = $('[data-found]', form);
    const search = now('search');
    button.disabled = true;
    found.textContent = 'Searches for "Rust programming language"';
    const text = await api('/api/try-search', { search }).then(
      ({ count: n, first }) => (n ? `It works. The first result is "${first}".` : 'The search gives no results.'), problemText);
    button.disabled = false;
    if (now('search') === search) found.textContent = text;
  };
  $('[data-do=notice]', form).onclick = async () => {
    $('[data-noticed]', form).textContent = await api('/api/notice').then(() => 'Look at the corner of your screen.', problemText);
  };
  $('[data-do=quit]', form).onclick = async () => {
    const lost = [[office.general, ...office.desks].some((d) => d.status !== 'idle') && 'Someone is at work. The work stops.',
      office.desks.some((d) => d.next) && 'The timers wait until you open the office again.'].filter(Boolean);
    $('#dialog').close();
    if (lost.length && !await confirmed('Close the office?', lost.join(' '), 'Close the office')) return;
    await attempt(() => api('/api/quit'));
    window.close();
  };
  showDialog('Settings', form);
  $('#dialog').classList.add('large');
}
