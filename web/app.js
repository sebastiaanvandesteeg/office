import {
  $, $$, ACCESS, DAYS, GENERAL, LOGINS, MARCH, api, attempt, clock, companyOf, confirmed, count, date, deskOf, engineName, folderName, goesOnline, isHex, loadLogin,
  loadModels, make, modelName, models, momentsOf, office, showDialog, signIn, soon, toast, when,
} from './base.js';
import { acceptFiles, addedFiles, hasFiles, packed, sent } from './added.js';
import { drawGit, gitFacts, refreshGit, tileSign } from './git.js';
import { icon } from './icons.js';
import { logo, logoOf } from './logos.js';
import { HAIRS, SHIRTS, SKINS, YOU, face, newShirt, randomLook, shade } from './people.js';
import { markFiles, reveal } from './places.js';
import { lookAt } from './look.js';
import { addDesk, drawSetup, hasUnsaved, officeForm } from './settings.js';
import { escape, markdown } from './text.js';
import { showParade, showWorld, worldOf } from './worlds.js';

// A conversation on the page: its items, and the number of the last event that they include.
// "open" is the one of the open agent. The general chat is always on the overview.
const open = { id: null, place: '#desk', tab: 'talk', items: [], rev: 0, waiting: null };
const general = { id: GENERAL, place: '#general', tab: 'talk', items: [], rev: 0, waiting: [] };
// The texts that you did not send yet. They survive a reload after an update.
const drafts = new Map(JSON.parse(sessionStorage.getItem('drafts') ?? '[]'));
sessionStorage.removeItem('drafts');
const finished = new Set();

const dress = (desk) => { desk.look.shirt = newShirt(desk.look.shirt); return desk; };
/** The logo and the short name of a model, such as "Haiku" or "qwen4:35b". */
const modelBadge = (desk) => `<span class="model">${logo(desk)}<span>${escape(modelName(desk).replace(/^(Claude|Copilot|OpenAI) (?=.)/, '').split('/').at(-1))}</span></span>`;
/** The next moment of a timer: "10:00" today, "Tomorrow 08:00", "Friday 08:00", or with a date. */
function nextOf(desk) {
  if (!desk.next) return '';
  const days = Math.round((new Date(desk.next).setHours(0, 0, 0, 0) - new Date().setHours(0, 0, 0, 0)) / 864e5);
  const day = days < 1 ? '' : days === 1 ? 'Tomorrow ' : days < 7 ? `${DAYS[(new Date(desk.next).getDay() + 6) % 7]} ` : `${date.format(desk.next)} `;
  return day + clock.format(desk.next);
}

const openTasks = (desk) => desk.tasks.filter((t) => t.state !== 'done').length;

let lost = false;
let build;
const page = crypto.randomUUID();
const source = new EventSource(`/api/events?page=2&id=${page}`);

// The office sends a notification only when none of its windows is in front.
// It also looks more often at the repository of the agent that you see.
let front;
function tellFront() {
  const now = { page, front: document.hasFocus() && !document.hidden, desk: open.id ?? '' };
  if (JSON.stringify(now) === front) return;
  front = JSON.stringify(now);
  api('/api/front', now).catch(() => { front = undefined; });
}
source.onopen = () => {
  front = undefined;
  tellFront();
};
['focus', 'blur'].forEach((type) => addEventListener(type, tellFront));
document.addEventListener('visibilitychange', tellFront);
source.onerror = () => {
  lost = true;
  toast('The office is closed. Start it again to continue.', true);
};
source.onmessage = ({ data }) => {
  const event = JSON.parse(data);
  if (event.type === 'state') {
    // A newer version of the program runs now, so get its interface too.
    if (build && build !== event.build) {
      [open, general].forEach(keepDraft);
      sessionStorage.setItem('drafts', JSON.stringify([...drafts]));
      location.reload();
      return;
    }
    build = event.build;
    event.desks.forEach(dress);
    const first = !office.general;
    Object.assign(office, { desks: event.desks, general: event.general, settings: event.settings, accounts: event.accounts, limit: event.limit, chatgpt: event.chatgpt ?? [] });
    drawOffice();
    drawGeneral();
    if (open.id && !deskOf(open.id)) goHome();
    // After a break in the connection, events are missing.
    if (lost && open.id) loadItems(open);
    if (lost || first) loadItems(general);
    // A notification can open the window for one agent.
    if (first && location.hash) {
      show(location.hash.slice(1));
      history.replaceState(null, '', '/');
    }
    if (lost) toast('');
    lost = false;
  } else if (event.type === 'desk' && event.desk.id === GENERAL) {
    const before = office.general;
    office.general = event.desk;
    const looksAtIt = !open.id && document.hasFocus();
    if (event.desk.status !== 'idle') finished.delete(GENERAL);
    else if (before.status !== 'idle' && !looksAtIt) finished.add(GENERAL);
    drawGeneral();
    drawSummary();
  } else if (event.type === 'desk') {
    const at = office.desks.findIndex((d) => d.id === event.desk.id);
    if (at < 0) return;
    const before = office.desks[at];
    office.desks[at] = dress(event.desk);
    const looksAtIt = open.id === event.desk.id && open.tab === 'talk' && document.hasFocus();
    if (event.desk.status !== 'idle') finished.delete(event.desk.id);
    else if (before.status !== 'idle' && !looksAtIt) finished.add(event.desk.id);
    drawTile(event.desk);
    drawFace(event.desk);
    drawSummary();
    if (open.id) drawPeople();
    if (open.id === event.desk.id) refreshDesk(before);
  } else if (event.type === 'show') show(event.desk);
  else {
    const talk = [open, general].find(({ id }) => id === event.desk);
    if (talk?.waiting) talk.waiting.push(event);
    else if (talk) apply(talk, event);
  }
};

/** Goes to the conversation of a notification. */
async function show(id) {
  if ($('#dialog').open || !deskOf(id)) return;
  if (id !== GENERAL) {
    openDesk(id, 'talk');
    return;
  }
  await goHome();
  showRecent(true);
}

function apply(talk, event) {
  if (event.rev <= talk.rev) return;
  talk.rev = event.rev;
  if (event.type === 'cleared') {
    talk.items = [];
    if (talk.tab === 'talk') drawTalk(talk);
  } else if (event.type === 'item') {
    const at = talk.items.findLastIndex((i) => i.id === event.item.id);
    if (at < 0) talk.items.push(event.item);
    else talk.items[at] = event.item;
    drawItem(talk, at < 0 ? talk.items.length - 1 : at);
  } else if (event.type === 'delta') {
    const item = talk.items.findLast((i) => i.id === event.item);
    if (item) {
      item.text += event.text;
      changed.set(item, talk);
      requestAnimationFrame(drawChanged);
    }
  }
}

// Colors and light

const mix = (hex, other, part) => `#${[1, 3, 5].map((at) => Math.round(
  parseInt(hex.slice(at, at + 2), 16) * (1 - part) + parseInt(other.slice(at, at + 2), 16) * part,
).toString(16).padStart(2, '0')).join('')}`;
const brightness = (hex) => {
  const [r, g, b] = [1, 3, 5].map((at) => (parseInt(hex.slice(at, at + 2), 16) / 255) ** 2.2);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const shirtOf = (desk) => (isHex(desk.look.shirt) ? desk.look.shirt : SHIRTS[0]);
const isLight = () => document.documentElement.dataset.theme === 'light';

/** The color of a name: the shirt, but always clear enough to read on the background. */
function nameColor(desk) {
  let color = shirtOf(desk);
  for (let n = 0; n < 12; n += 1) {
    const light = brightness(color);
    if (isLight() ? light < 0.17 : light > 0.33) break;
    color = shade(color, isLight() ? -0.12 : 0.12);
  }
  return color;
}

const paint = (node, desk) => {
  node.style.setProperty('--shirt', shirtOf(desk));
  node.style.setProperty('--name', nameColor(desk));
};

function drawLight() {
  const { theme, accent, floor } = office.settings;
  const time = new Date();
  const hour = time.getHours() + time.getMinutes() / 60;
  const root = document.documentElement;
  const shown = theme === 'clock' ? (hour >= 7 && hour < 18.5 ? 'light' : 'dark') : theme;
  const before = root.dataset.theme;
  root.dataset.theme = ['dark', 'midnight', 'light'].includes(shown) ? shown : 'dark';
  // Without a choice of your own, the theme or custom.css decides.
  if (isHex(floor)) root.style.setProperty('--floor-now', isLight() ? mix(floor, '#ffffff', 0.84) : floor);
  else root.style.removeProperty('--floor-now');
  if (isHex(accent)) {
    root.style.setProperty('--accent', accent);
    root.style.setProperty('--on-accent', brightness(accent) > 0.3 ? '#101218' : '#ffffff');
  } else ['--accent', '--on-accent'].forEach((name) => root.style.removeProperty(name));
  // Names have another color on a light background.
  if (before !== root.dataset.theme) {
    office.desks.forEach((d) => { drawTile(d); drawFace(d); });
    if (open.id) drawDesk();
    if (office.general) paint($('#general'), office.general);
  }
  // The pages of the agents get the new colors too.
  for (const frame of $$('iframe[data-page]')) {
    const url = pageUrl(frame.dataset.page);
    if (frame.getAttribute('src') !== url) frame.src = url;
  }
}
setInterval(drawLight, 20_000);

// The rail

const activityOf = (desk) => ({
  waiting: `Waits for you: ${desk.activity}`,
  busy: desk.activity,
  idle: finished.has(desk.id) ? 'Finished' : desk.tray.length ? 'Has a note for you' : desk.next ? `Next task: ${nextOf(desk)}` : 'No work now',
}[desk.status]);

function drawRail() {
  const faces = $('#faces');
  const old = new Map($$('.stop', faces).map((node) => [node.dataset.id, node]));
  faces.replaceChildren(...office.desks.map((desk) => old.get(desk.id) ?? newFace(desk.id)));
  office.desks.forEach(drawFace);
  drawHome();
}

/** On the page of an agent, the button of the overview shows what the general chat does. */
function drawHome() {
  const home = $('#home');
  const status = open.id ? office.general?.status ?? 'idle' : 'idle';
  const ready = Boolean(open.id) && finished.has(GENERAL);
  home.classList.toggle('here', !open.id);
  home.classList.toggle('news', status === 'waiting' || ready);
  const mark = $('.mark', home);
  mark.hidden = status === 'idle';
  mark.dataset.status = status;
  mark.textContent = status === 'waiting' ? '!' : '';
  const text = { waiting: 'waits for you', busy: 'is at work', idle: ready ? 'is ready' : '' }[status];
  $('button', home).setAttribute('aria-label', `Overview${text ? `. ${office.general.name} ${text}` : ''}`);
}

function newFace(id) {
  const node = make(`<div class="stop" data-id="${escape(id)}"><button class="face"><span class="avatar"></span></button><span class="mark"></span></div>`);
  $('button', node).onclick = () => openDesk(id);
  return node;
}

function drawFace(desk) {
  const node = $(`#faces [data-id="${CSS.escape(desk.id)}"]`);
  if (!node) return;
  paint(node, desk);
  const key = JSON.stringify(desk.look);
  if (node.dataset.key !== key) {
    node.dataset.key = key;
    $('.avatar', node).innerHTML = face(desk.look);
  }
  node.classList.toggle('here', open.id === desk.id);
  node.classList.toggle('news', finished.has(desk.id) || desk.status === 'waiting' || desk.tray.length > 0);
  const mark = $('.mark', node);
  mark.dataset.status = desk.status;
  mark.textContent = desk.status === 'waiting' ? '!' : desk.tray.length || '';
  const button = $('button', node);
  button.setAttribute('aria-label', `${desk.name}, ${modelName(desk)}. ${activityOf(desk)}`);
  button.toggleAttribute('aria-current', open.id === desk.id);
}

function showTip(event) {
  const button = event.target.closest?.('#rail .face');
  const tip = $('#tip');
  tip.classList.toggle('on', Boolean(button));
  if (!button) return;
  const desk = deskOf(button.parentElement.dataset.id);
  tip.innerHTML = desk ? `${escape(desk.name)}<small>${escape(activityOf(desk))}</small>` : escape(button.getAttribute('aria-label'));
  const box = button.getBoundingClientRect();
  tip.style.left = `${box.right + 16}px`;
  tip.style.top = `${box.top + box.height / 2}px`;
}
for (const type of ['mouseover', 'focusin']) $('#rail').addEventListener(type, showTip);
for (const type of ['mouseleave', 'focusout', 'click']) $('#rail').addEventListener(type, () => $('#tip').classList.remove('on'));

// The overview

const meter = (part) => `<span class="meter">${Array.from({ length: 10 }, (_, n) => `<i${n < Math.ceil(part * 10) ? ' class="on"' : ''}></i>`).join('')}</span>`;
const percent = (part) => `${Math.round(part * 100)}%`;

const limitName = (minutes) => ({ 300: '5-hour limit', 1440: 'daily limit', 10080: 'weekly limit' }[minutes] ?? (minutes >= 28 * 1440 ? 'monthly limit' : 'limit'));
const limitText = ({ used, minutes, resets }) => `${limitName(minutes)}: ${percent(used)} used${resets > Date.now() ? `, starts again ${soon(resets)}` : ''}`;
/** The limit of your ChatGPT plan that is nearest to its end. */
const chatLimit = () => office.chatgpt.toSorted((a, b) => b.used - a.used || b.minutes - a.minutes)[0];
const usesOpenAI = () => [office.general, ...office.desks].some((desk) => desk?.engine === 'openai');

const agents = (n) => (n === 1 ? '1 agent' : `${n} agents`);

function drawSummary() {
  const list = (status) => office.desks.filter((d) => d.status === status);
  const [busy, waiting] = ['busy', 'waiting'].map(list);
  const [first] = waiting;
  const headline = !office.desks.length ? 'Hire your first agent'
    : waiting.length === 1 ? `${first.name} waits for you`
      : waiting.length ? `${agents(waiting.length)} wait for you`
        : busy.length ? `${agents(busy.length)} at work` : 'All agents are free';
  // Write it only after a change, so that a screen reader says it once.
  if ($('#headline').textContent !== headline) $('#headline').textContent = headline;
  const chips = [];
  if (waiting.length) chips.push('<button class="chip" data-first><i class="dot waiting"></i>Answer the question</button>');
  if (waiting.length && busy.length) chips.push(`<span class="chip"><i class="dot busy"></i>${busy.length} at work</span>`);
  if (office.limit !== null) chips.push(`<span class="chip">${logo({ engine: 'claude' })}Claude limit ${meter(office.limit)} ${Math.round(office.limit * 100)}%</span>`);
  const chat = usesOpenAI() && chatLimit();
  if (chat) chips.push(`<span class="chip" title="${escape(office.chatgpt.map((one) => `ChatGPT ${limitText(one)}`).join('\n'))}">${logo({ engine: 'openai' })}ChatGPT limit ${meter(chat.used)} ${percent(chat.used)}</span>`);
  $('#summary').innerHTML = chips.join('');
  const button = $('#summary [data-first]');
  if (button) button.onclick = () => openDesk(first.id);
  const questions = waiting.length + (office.general?.status === 'waiting' ? 1 : 0);
  document.title = `${questions ? `(${questions}) ` : ''}${office.settings.officeName || 'The Office'}`;
  if (!$('#room').hidden) showParade($('#parade'), office.desks.length ? office.desks : EXAMPLES);
}

const EXAMPLES = [['side', 0, 0, 3, 1, 0], ['curly', 4, 0, 2, 0, 1], ['bun', 0, 4, 3, 0, 0], ['cap', 1, 5, 1, 0, 0]].map(([hairStyle, hair, skin, shirt, headset, glasses]) => ({
  status: 'busy', look: { hairStyle, hair: HAIRS[hair], skin: SKINS[skin], shirt: SHIRTS[shirt], headset: Boolean(headset), glasses: Boolean(glasses), item: 'none' },
}));

function drawOffice() {
  $('#sign').textContent = office.settings.officeName || 'The Office';
  drawLight();
  drawSummary();
  drawRail();
  const floor = $('#floor');
  const old = new Map($$('.tile[data-id]', floor).map((node) => [node.dataset.id, node]));
  if (office.desks.length) {
    const add = make('<div class="tile empty-tile"><button class="seat"><span class="plus"></span>Add an agent</button></div>');
    $('button', add).onclick = () => newAgent();
    floor.replaceChildren(...office.desks.map((d) => old.get(d.id) ?? newTile(d.id)), add);
    office.desks.forEach(drawTile);
    if (open.id && deskOf(open.id)) drawPeople();
    return;
  }
  if ($('.welcome', floor)) return;
  const welcome = make(`<section class="welcome"><div class="scene"></div>
    <div><p>Each agent has its own project folder, its own conversation and its own tile here. The tile shows a world that fits the work. Where does the first one run? You can also ask <b data-chat></b> to set it up.</p>
    <button class="option" data-engine="ollama">${logoOf('ollama')}<b>On this computer</b><small>A local model through Ollama. Nothing leaves your computer.</small></button>
    <button class="option" data-engine="claude">${logoOf('claude')}<b>Claude</b><small>Uses your Claude Code login.</small></button>
    <button class="option" data-engine="copilot">${logoOf('copilot')}<b>GitHub Copilot</b><small>Uses your GitHub login.</small></button>
    <button class="option" data-engine="openai">${logoOf('openai')}<b>OpenAI</b><small>Uses your ChatGPT login.</small></button></div></section>`);
  $$('button', welcome).forEach((b) => { b.onclick = () => newAgent(b.dataset.engine); });
  floor.replaceChildren(welcome);
  showWorld($('.scene', welcome), { world: 'code', look: { ...EXAMPLES[0].look, item: 'duck' }, status: 'busy' });
}

/** Opens the form for a new agent. The first one gets a shirt that nobody else has. */
function newAgent(engine = 'ollama') {
  const used = office.desks.map((d) => d.look.shirt);
  const look = randomLook();
  look.shirt = SHIRTS.find((shirt) => !used.includes(shirt)) ?? look.shirt;
  addDesk(engine, look, async (id) => {
    // The event with the new agent can arrive after the answer of the server.
    for (let n = 0; n < 40 && !deskOf(id); n += 1) await new Promise((done) => setTimeout(done, 25));
    if (deskOf(id)) openDesk(id);
  });
}

function newTile(id) {
  const node = make(`<article class="tile" data-id="${escape(id)}" draggable="true"><button class="seat"><span class="scene"></span>
    <span class="about"><span class="who"><b></b><span class="now"></span></span><span class="job"></span></span><span class="runs"></span></button><span class="signs"></span></article>`);
  $('.seat', node).onclick = () => openDesk(id);
  $('.seat', node).onkeydown = (event) => {
    const step = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
    if (!event.altKey || !step) return;
    event.preventDefault();
    const ids = office.desks.map((d) => d.id);
    const at = ids.indexOf(id);
    if (at + step >= 0 && at + step < ids.length) move(id, ids[at + step]).then(() => $('.seat', node).focus());
  };
  node.ondragstart = (event) => {
    event.dataTransfer.setData('text/desk', id);
    event.dataTransfer.effectAllowed = 'move';
    node.classList.add('dragged');
  };
  node.ondragend = () => node.classList.remove('dragged');
  node.ondragover = (event) => {
    if (!event.dataTransfer.types.includes('text/desk')) return;
    event.preventDefault();
    node.classList.add('target');
  };
  node.ondragleave = () => node.classList.remove('target');
  node.ondrop = (event) => {
    event.preventDefault();
    node.classList.remove('target');
    move(event.dataTransfer.getData('text/desk'), id);
  };
  return node;
}

/** Puts an agent in the place of another agent. */
const move = (id, place) => attempt(async () => {
  if (id === place) return;
  const ids = office.desks.map((d) => d.id);
  const to = ids.indexOf(place);
  ids.splice(ids.indexOf(id), 1);
  ids.splice(to, 0, id);
  await api('/api/order', ids);
});

const sceneOf = (desk) => ({ world: worldOf(desk), look: desk.look, status: desk.status, notes: desk.tray.length });

/** What the agent works on, or did last. */
function jobOf(desk) {
  const text = desk.tasks.find((t) => t.state === 'doing')?.text ?? desk.work[0] ?? desk.role;
  return text.trim().split('\n')[0];
}

/** The state in one or two words. Only an agent at work needs a time. */
const stateOf = (desk) => ({
  waiting: 'Needs you',
  busy: timeOf(desk),
  idle: finished.has(desk.id) ? 'Finished' : desk.tray.length ? 'New note' : desk.next ? `Next: ${nextOf(desk)}` : 'Free',
}[desk.status]);

function timeOf(desk) {
  const seconds = Math.max(0, Math.round((Date.now() - desk.since) / 1000));
  return seconds < 60 ? `${seconds} s` : seconds < 3600 ? `${Math.floor(seconds / 60)} min` : `${Math.floor(seconds / 3600)} h ${Math.floor((seconds % 3600) / 60)} min`;
}

function drawTile(desk) {
  const node = $(`.tile[data-id="${CSS.escape(desk.id)}"]`);
  if (!node) return;
  node.dataset.status = desk.status;
  paint(node, desk);
  showWorld($('.scene', node), sceneOf(desk));
  const job = jobOf(desk);
  $('.job', node).textContent = job || 'No task yet';
  $('.job', node).classList.toggle('none', !job);
  const now = desk.status === 'waiting' ? `Can I do this? ${desk.activity}` : activityOf(desk);
  // Keep the moving blocks in the page, so that they do not start again.
  const line = $('.now', node);
  if (line.dataset.status !== desk.status) {
    line.dataset.status = desk.status;
    line.innerHTML = `${desk.status === 'busy' ? MARCH : ''}<span></span>`;
  }
  $(':scope > span:last-child', line).textContent = stateOf(desk);
  $('.who b', node).textContent = desk.name;
  const runs = $('.runs', node);
  if (runs.dataset.key !== modelName(desk)) {
    runs.dataset.key = modelName(desk);
    runs.innerHTML = modelBadge(desk);
  }
  const sign = tileSign(desk);
  const signs = $('.signs', node);
  if (signs.dataset.key !== sign) {
    signs.dataset.key = sign;
    signs.innerHTML = sign;
  }
  // The details are one hover away.
  const branch = desk.git && !desk.git.detached && desk.git.branch;
  $('.about', node).title = [job, now, `${modelName(desk)}, ${folderName(desk.folder)}${branch ? `, branch ${branch}` : ''}`].filter(Boolean).join('\n');
  $('.seat', node).setAttribute('aria-label', `${desk.name}, ${modelName(desk)}. ${job || 'No task yet'}. ${now}`);
}
setInterval(() => {
  if (open.id || document.hidden) return;
  office.desks.forEach((d) => {
    const state = $(`.tile[data-id="${CSS.escape(d.id)}"] .now > span:last-child`);
    if (state && state.textContent !== stateOf(d)) state.textContent = stateOf(d);
  });
}, 1000);

// Go to an agent, and back

/** Lets the drawing grow from the overview to its place in the sidebar, or shrink back. */
async function walk(id, change) {
  const tile = $(`.tile[data-id="${CSS.escape(id ?? '')}"] .scene`);
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  if (!document.startViewTransition || still || !tile) return change();
  const leaves = !open.id;
  if (leaves) tile.style.viewTransitionName = 'scene';
  const step = document.startViewTransition(() => {
    tile.style.viewTransitionName = leaves ? '' : 'scene';
    change();
  });
  const done = () => { tile.style.viewTransitionName = ''; };
  step.ready.catch(() => {});
  step.finished.then(done, done);
  await step.updateCallbackDone;
}

function keepDraft(talk) {
  const box = $(`${talk.place} .composer textarea`);
  if (box && talk.id) drafts.set(talk.id, box.value);
}

async function goHome() {
  if (!open.id) return;
  keepDraft(open);
  const { id } = open;
  await walk(id, () => {
    open.id = null;
    $('#desk').hidden = true;
    $('#room').hidden = false;
    finished.delete(GENERAL);
    tellFront();
    toEnd(bodyOf(general));
    drawRail();
    drawSummary();
    office.desks.forEach(drawTile);
  });
  $(`.tile[data-id="${CSS.escape(id)}"] .seat`)?.focus({ preventScroll: true });
}

async function openDesk(id, tab) {
  if (open.id === id && !tab) return;
  keepDraft(open);
  const desk = deskOf(id);
  const change = () => {
    const urgent = desk.status !== 'waiting' && desk.tray.length ? 'notes' : 'talk';
    Object.assign(open, { id, tab: tab ?? urgent, items: [], rev: 0, waiting: [] });
    finished.delete(id);
    tellFront();
    $('#room').hidden = true;
    $('#desk').hidden = false;
    drawRail();
    drawTile(desk);
    drawDesk();
  };
  if (open.id) change();
  else await walk(id, change);
  await loadItems(open);
}

async function loadItems(talk) {
  const { id } = talk;
  // Events that arrive during the load wait here.
  talk.waiting ??= [];
  const answer = await attempt(() => api(`/api/desks/${id}/items`, null, 'GET'));
  if (talk.id !== id || !answer) return;
  const { waiting } = talk;
  Object.assign(talk, { items: answer.items, rev: answer.rev, waiting: null });
  // After a start, old messages of the general chat stay closed.
  if (talk === general) recent ||= deskOf(id).status !== 'idle' || Date.now() - (talk.items.at(-1)?.at ?? 0) < 10 * 60_000;
  if (talk.tab === 'talk') drawTalk(talk);
  (waiting ?? []).forEach((event) => apply(talk, event));
}

// The general chat

function drawGeneral() {
  const panel = $('#general');
  const desk = office.general;
  paint(panel, desk);
  // The name is above the messages and in the welcome text.
  $$('[data-chat]').forEach((n) => { n.textContent = desk.name; });
  const key = `${modelName(desk)} ${desk.name}`;
  if (panel.dataset.key !== key) {
    panel.dataset.key = key;
    keepDraft(general);
    drawComposer(general);
    drawTalk(general);
  }
  drawTyping(general);
  drawHome();
}

/** What the page shows of a conversation. The general chat is small, so it has only your last two
    messages with their answers, and no thoughts or steps that went well. */
function shownItems(talk) {
  if (talk === open) return talk.items;
  const start = talk.items.indexOf(talk.items.filter((i) => i.kind === 'user').at(-2));
  return talk.items.slice(Math.max(0, start)).filter((i) => i.kind !== 'think' && !(i.kind === 'tool' && i.ok !== false));
}

/** Opens or closes the messages above the text box of the general chat. */
let recent = false;
function showRecent(on) {
  recent = on;
  const any = shownItems(general).length > 0;
  $('#general .recent').hidden = !on || !any;
  $('#general [data-do=show]').hidden = on || !any;
  if (on) toEnd(bodyOf(general));
}

// One agent

const TABS = {
  talk: ['hash', 'conversation'], tasks: ['tasks', 'tasks'], notes: ['note', 'notes'], git: ['branch', 'git'],
  desk: ['sliders', 'agent settings'],
};
const goTo = (tab) => {
  keepDraft(open);
  open.tab = tab;
  drawTab();
};
const chooseModel = () => {
  goTo('desk');
  $('#body form').openPart('model');
};
let showPeople = localStorage.getItem('people') !== 'no';

function drawDesk() {
  const section = $('#desk');
  section.innerHTML = `<aside id="side"><div class="scene"></div>
      <div class="owner"><h2></h2><p><span class="dot"></span><span></span></p></div>
      <nav class="channels" aria-label="Parts of this agent">${Object.entries(TABS).map(([id, [sign, label]]) => `<button class="channel" data-tab="${id}">${icon(sign)}<span>${label}</span></button>`).join('')}</nav>
      <p class="group">Project</p><div class="facts"></div><div class="engine"></div></aside>
    <div id="talk"><header id="top"></header><div id="body" class="body"></div><footer id="foot" class="foot"></footer></div>
    <aside id="people" aria-label="All agents"></aside>`;
  $$('[data-tab]', section).forEach((b) => {
    b.onclick = () => goTo(b.dataset.tab);
  });
  drawPeople();
  drawTab();
}

function drawSide() {
  const desk = deskOf(open.id);
  const side = $('#side');
  paint($('#desk'), desk);
  $('#desk').setAttribute('aria-label', desk.name);
  showWorld($('.scene', side), sceneOf(desk));
  $('.owner h2', side).textContent = desk.name;
  $('.owner .dot', side).className = `dot ${desk.status}`;
  $('.owner p span:last-child', side).textContent = activityOf(desk);
  for (const button of $$('[data-tab]', side)) {
    const { tab } = button.dataset;
    button.hidden = tab === 'git' && !desk.git;
    if (tab === open.tab) button.setAttribute('aria-current', 'page');
    else button.removeAttribute('aria-current');
    $('.number, .red', button)?.remove();
    const [count, kind] = { notes: [desk.tray.length, 'red'], tasks: [openTasks(desk), 'number'], git: [desk.git?.changes, 'number'], desk: [hasUnsaved(desk.id) && 'Not saved', 'number'] }[tab] ?? [0, ''];
    if (count) button.insertAdjacentHTML('beforeend', `<span class="${kind}">${count}</span>`);
  }
  $('.facts', side).innerHTML = `<button data-go="folder" title="${escape(desk.folder)}\nShow this folder in Explorer">${icon('folder')}<span>${escape(folderName(desk.folder))}</span></button>
    ${gitFacts(desk)}
    <div>${logo(desk)}<span>${escape(modelName(desk))}</span></div>
    <div${desk.access === 'all' ? ' class="open"' : ''}>${icon(desk.access === 'all' ? 'unlock' : 'lock')}<span>${ACCESS[desk.access]}</span></div>
    ${goesOnline(desk) ? `<div>${icon('globe')}<span>Can use the internet</span></div>` : ''}
    ${desk.next ? `<div title="${escape(desk.timer.task)}">${icon('timer')}<span>${escape(momentsOf(desk.timer.when))}</span></div>` : ''}`;
  $$('[data-go]', side).forEach((b) => { b.onclick = () => (b.dataset.go === 'git' ? goTo('git') : reveal(desk.id, desk.folder)); });
  $('.engine', side).innerHTML = desk.engine === 'copilot' ? '<b>GitHub Copilot</b>Uses the limits of your GitHub plan.'
    : desk.engine === 'openai' ? chatFacts() : desk.engine === 'claude'
    ? `<b>Claude 5-hour limit <span>${office.limit === null ? '' : `${Math.round(office.limit * 100)}%`}</span></b>${office.limit === null ? 'You see it after the first answer.' : meter(office.limit)}`
    : `<b>Runs on this computer</b>${desk.speed ? `${Math.round(desk.speed)} tokens per second` : goesOnline(desk) ? 'Searches and page addresses go to the internet.' : 'Nothing leaves your computer.'}`;
}

function chatFacts() {
  const chat = chatLimit();
  if (!chat) return '<b>OpenAI</b>Uses the limits of your ChatGPT plan.';
  return `<b>ChatGPT ${limitName(chat.minutes)} <span>${percent(chat.used)}</span></b>${meter(chat.used)}${chat.resets > Date.now() ? `<small>Starts again ${soon(chat.resets)}</small>` : ''}`;
}

function drawTop() {
  const desk = deskOf(open.id);
  const [sign, label] = TABS[open.tab];
  const about = {
    talk: desk.role.trim() || `${desk.name} works in ${desk.folder}`,
    tasks: `What ${desk.name} must do`,
    notes: 'Notes from other agents wait here for your approval',
    git: 'The branch, the changes and the pipelines of this project',
    desk: `How ${desk.name} looks and works`,
  }[open.tab];
  $('#top').innerHTML = `${icon(sign)}<h3>${label}</h3><p title="${escape(about)}">${escape(about)}</p>
    <button class="tool-button" data-do="people" aria-label="Show all agents" title="Show all agents" aria-pressed="${showPeople}">${icon('people')}</button>`;
  $('#top [data-do=people]').onclick = () => {
    showPeople = !showPeople;
    localStorage.setItem('people', showPeople ? 'yes' : 'no');
    drawTop();
    drawPeople();
  };
}

function drawPeople() {
  const box = $('#people');
  if (!box) return;
  box.hidden = !showPeople;
  const groups = [['waiting', 'Waits for you'], ['busy', 'At work'], ['idle', 'Free']];
  const focus = document.activeElement?.closest?.('.person')?.dataset.id;
  box.innerHTML = groups.map(([status, label]) => {
    const people = office.desks.filter((d) => d.status === status);
    return people.length ? `<p class="group">${label}: ${people.length}</p>${people.map((d) => `<button class="person ${status === 'idle' && (finished.has(d.id) || d.tray.length) ? 'news' : status}" data-id="${escape(d.id)}" ${d.id === open.id ? 'aria-current="true"' : ''}>
      <span class="pic"><span class="avatar">${face(d.look)}</span><i class="dot ${status}"></i></span>
      <div><b>${escape(d.name)}</b><small>${escape(status === 'idle' && !finished.has(d.id) && !d.tray.length ? folderName(d.folder) : activityOf(d))}</small></div></button>`).join('')}` : '';
  }).join('');
  $$('.person', box).forEach((b) => {
    paint(b, deskOf(b.dataset.id));
    b.onclick = () => openDesk(b.dataset.id);
    if (b.dataset.id === focus) b.focus();
  });
}

function drawTab() {
  drawSide();
  drawTop();
  $('#foot').replaceChildren();
  if (open.tab === 'talk') drawComposer(open);
  $('#body').classList.toggle('full', open.tab === 'desk');
  const talk = () => goTo('talk');
  ({
    talk: () => drawTalk(open), tasks: drawTasks, notes: drawNotes, git: () => drawGit(open.id, $('#body'), talk),
    desk: () => drawSetup(open.id, $('#body'), { hasTalk: () => open.items.length > 0, talk, changed: drawSide }),
  })[open.tab]();
}

const SETUP = ['name', 'role', 'engine', 'model', 'folder', 'account', 'access', 'thinking', 'internet', 'context', 'connectors', 'notes', 'timer', 'look'];

/** Updates the desk after a change, without a new form while you type in it. */
function refreshDesk(before) {
  const desk = deskOf(open.id);
  drawSide();
  const differs = (part) => JSON.stringify(before[part]) !== JSON.stringify(desk[part]);
  if (open.tab === 'tasks' && (differs('tasks') || before.status !== desk.status)) drawTasks();
  if (open.tab === 'notes' && differs('tray')) drawNotes();
  if (open.tab === 'git' && (differs('git') || before.status !== desk.status)) {
    if (before.git && desk.git) refreshGit(desk.id, $('#body'), () => goTo('talk'));
    else drawTab();
  }
  // Another window or the general chat can change the settings. Your own changes here stay.
  if (open.tab === 'desk' && !hasUnsaved(desk.id) && SETUP.some(differs)) drawTab();
  if (differs('name') || differs('role') || differs('folder')) drawTop();
  if (open.tab === 'talk') drawTyping(open);
}

// Conversation

const bodyOf = (talk) => $(`${talk.place} .body`);

function drawComposer(talk) {
  const desk = deskOf(talk.id);
  const small = talk === general;
  const form = make(`<form class="composer">${small ? `<button type="button" class="tool-button" data-do="model" aria-label="${escape(modelName(desk))}. Choose another model"
      title="${escape(modelName(desk))}\n${desk.engine === 'ollama' ? 'This conversation stays on your computer.' : `This conversation goes to ${companyOf(desk.engine)}, with the names, job descriptions, folders and timers of your agents.`}">${logo(desk)}</button>` : ''}
    <textarea rows="1" aria-label="Message to ${escape(desk.name)}" placeholder="Message ${escape(desk.name)}${small ? ' about your agents' : ''}"></textarea>
    ${small ? `<button type="button" class="tool-button" data-do="show" aria-label="Show the last messages" title="Show the last messages" hidden>${icon('up')}</button>` : ''}
    <button type="button" class="tool-button stop-work" aria-label="Stop the work" title="Stop the work">${icon('stop')}</button>
    <button class="tool-button send" aria-label="Send" title="Send">${icon('send')}</button></form>`);
  const box = $('textarea', form);
  const grow = () => {
    box.style.height = 'auto';
    box.style.height = `${box.scrollHeight}px`;
  };
  box.value = drafts.get(desk.id) ?? '';
  box.oninput = grow;
  box.onkeydown = (event) => {
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      form.requestSubmit();
    }
    if (event.key === 'Escape' && small) showRecent(false);
  };
  if (small) {
    $('[data-do=model]', form).onclick = () => openSettings('general');
    $('[data-do=show]', form).onclick = () => showRecent(true);
  } else acceptFiles(form, desk);
  form.onsubmit = (event) => {
    event.preventDefault();
    const text = box.value.trim();
    if (form.inert || !text && !hasFiles(desk.id)) return;
    attempt(async () => {
      // Large files take a moment, and a second Enter must not send them again.
      form.inert = true;
      try {
        await api(`/api/desks/${desk.id}/send`, { text, files: small ? [] : await packed(desk.id) });
        if (!small) sent(desk.id);
        drafts.delete(desk.id);
        box.value = '';
        grow();
      } finally {
        form.inert = false;
        box.focus();
      }
    });
  };
  $('.stop-work', form).onclick = () => attempt(() => api(`/api/desks/${desk.id}/stop`));
  $(`${talk.place} .foot`).replaceChildren(form, make('<div class="typing"></div>'));
  drawTyping(talk);
  requestAnimationFrame(grow);
  if (talk === open) box.focus();
}

function drawTyping(talk) {
  const desk = deskOf(talk.id);
  const line = $(`${talk.place} .typing`);
  if (!line) return;
  $(`${talk.place} .stop-work`).hidden = desk.status === 'idle';
  const text = { busy: desk.activity, waiting: 'waits for your answer' }[desk.status];
  // Keep the dots in the page, so that their movement does not start again.
  if (!text) line.replaceChildren();
  else {
    if (!$('.dots', line)) line.innerHTML = '<span class="dots"><i></i><i></i><i></i></span><span></span>';
    line.lastElementChild.innerHTML = `<b>${escape(desk.name)}</b> ${escape(text.charAt(0).toLowerCase() + text.slice(1))}`;
  }
}

const atEnd = (box) => box.scrollHeight - box.scrollTop - box.clientHeight < 90;
const toEnd = (box) => { box.scrollTop = box.scrollHeight; };
const dayOf = (at) => new Date(at).toDateString();
function drawTalk(talk) {
  const desk = deskOf(talk.id);
  const body = bodyOf(talk);
  const [follow, place] = [talk === open || atEnd(body), body.scrollTop];
  const list = make(`<div class="talk">${talk === open ? `<div class="intro"><div class="avatar">${face(desk.look)}</div>
    <h2>${escape(desk.name)}</h2><p>${escape(desk.name)} works in ${escape(folderName(desk.folder))} and knows nothing about the other agents.
    ${goesOnline(desk) ? 'This conversation stays on your computer, but searches and page addresses go to the internet.' : desk.engine === 'ollama' ? 'This conversation stays on your computer.' : `This conversation goes to ${companyOf(desk.engine)}.`}</p></div>` : ''}</div>`);
  list.dataset.files = talk.id;
  const items = talk.waiting ? [] : shownItems(talk);
  items.forEach((_, at) => list.append(...itemNodes(talk, items, at)));
  body.replaceChildren(list);
  markFiles(talk.id, list);
  if (talk === general) showRecent(recent);
  if (follow) toEnd(body);
  else body.scrollTop = place;
}

function drawItem(talk, at) {
  if (talk.tab !== 'talk') return;
  const item = talk.items[at];
  const body = bodyOf(talk);
  if (talk === general) {
    // A new message or question opens the messages again.
    if (['user', 'ask', 'error', 'limit'].includes(item.kind) && at === talk.items.length - 1 && !item.answer) recent = true;
    drawTalk(talk);
    if (item.kind === 'user') toEnd(body);
    return;
  }
  const follow = atEnd(body) || item.kind === 'user';
  // The work goes on, so the choice of another model is over.
  if (item.kind === 'user') $$('.go-on', body).forEach((box) => { box.hidden = true; });
  const nodes = itemNodes(talk, talk.items, at);
  const old = $(`[data-item="${item.id}"]`, body);
  if (old) {
    const [before, after] = [$('details', old), $('details', nodes.at(-1))];
    if (before && after) after.open = before.open;
    old.replaceWith(nodes.at(-1));
  } else $('.talk', body).append(...nodes);
  markFiles(talk.id, nodes.at(-1));
  if (follow) toEnd(body);
}

/** The items with new text, each with its conversation. */
const changed = new Map();
function drawChanged() {
  for (const talk of new Set(changed.values())) {
    const body = bodyOf(talk);
    if (talk.tab !== 'talk' || !body) continue;
    const follow = atEnd(body);
    for (const item of talk.items.filter((i) => changed.has(i))) {
      const text = $(`[data-item="${item.id}"] .text`, body);
      if (!text) continue;
      text.innerHTML = markdown(item.text);
      markFiles(talk.id, text.parentElement);
    }
    if (follow) toEnd(body);
  }
  changed.clear();
}

const FIELDS = {
  name: 'Name', engine: 'Runs on', model: 'Model', folder: 'Project folder', access: 'Permissions', role: 'Job description',
  thinking: 'Thinks before each answer', internet: 'Can use the internet', connectors: 'Uses your MCP servers', notes: 'Writes notes', timer: 'Timer',
};

/** A setting of an agent in words. */
function settingOf(key, value) {
  if (key === 'access') return ACCESS[value];
  if (key === 'engine') return engineName(value);
  if (key === 'timer') return value.on ? `${momentsOf(value.when)}: ${value.task}` : 'Off';
  if (typeof value === 'boolean') return value ? 'Yes' : 'No';
  return value || 'Empty';
}

/** The old and the new lines. The equal lines around them show once, without a color. */
function changeOf(old, now) {
  const [a, b] = [old, now].map((text) => (text ? text.split('\n') : []));
  const shorter = Math.min(a.length, b.length);
  let start = 0;
  while (start < shorter && a[start] === b[start]) start += 1;
  let end = 0;
  while (end < shorter - start && a.at(-1 - end) === b.at(-1 - end)) end += 1;
  const lines = (list, kind, sign) => list.map((line) => `<i class="${kind}">${sign} ${escape(line)}</i>`).join('');
  return lines(a.slice(0, start), '', ' ') + lines(a.slice(start, a.length - end), 'old', '-')
    + lines(b.slice(start, b.length - end), 'new', '+') + lines(b.slice(b.length - end), '', ' ');
}

/** The changes of one or more files. The first letter of a line is its kind. */
const DIFF = { '+': 'new', '-': 'old', '=': 'diff-name', '@': 'diff-gap' };
const diffOf = (text) => text.split('\n').map((line) => {
  const kind = DIFF[line[0]] ?? '';
  const words = { 'diff-name': line.slice(1), 'diff-gap': '...' }[kind] ?? `${line[0] ?? ' '} ${line.slice(1)}`;
  return `<i class="${kind}">${escape(words)}</i>`;
}).join('');

function showPreview(preview) {
  if (!preview?.type) return '';
  const notes = (preview.note ?? []).filter(Boolean).map((text) => `<p class="warning">${icon('warning')}<span>${escape(text)}</span></p>`).join('');
  if (preview.type === 'words') return `${preview.text ? `<pre>${escape(preview.text)}</pre>` : ''}${notes}`;
  if (preview.type === 'changes') {
    // For a new agent, the options that are off say nothing.
    const keys = Object.keys(FIELDS).filter((key) => key in preview.new && (preview.old || (key === 'timer' ? preview.new.timer.on : preview.new[key])));
    return `<dl class="settings">${keys.map((key) => `<div><dt>${FIELDS[key]}</dt><dd>${preview.old ? `<del>${escape(settingOf(key, preview.old[key]))}</del>` : ''}<ins>${escape(settingOf(key, preview.new[key]))}</ins></dd></div>`).join('')}</dl>${notes}`;
  }
  if (preview.type === 'edit') return `<pre class="change">${changeOf(preview.old, preview.new)}</pre>`;
  if (preview.type === 'diff') return `<pre class="change">${diffOf(preview.text)}</pre>`;
  if (preview.type === 'write') return `<pre class="change">${changeOf('', preview.text)}</pre>`;
  return `<pre>${escape(preview.text)}</pre>`;
}

// The pages that agents make. Each one runs in a closed frame. See src/pages.rs.

/** The heights of the pages, so nothing jumps when the conversation is drawn again. */
const heights = new Map();
function pageUrl(page, more = {}) {
  const { accent } = office.settings;
  const colors = isHex(accent) ? { accent, on: brightness(accent) > 0.3 ? '#101218' : '#ffffff' } : {};
  return `/api/pages/${encodeURIComponent(page)}?${new URLSearchParams({ theme: document.documentElement.dataset.theme, ...colors, ...more })}`;
}
const pageFrame = ({ page, title }, talk) => `<iframe data-page="${escape(page)}" data-talk="${escape(talk)}" title="${escape(title)}" sandbox="allow-scripts allow-forms" loading="lazy" src="${escape(pageUrl(page))}"></iframe>`;
const fileName = (title) => `${title.replace(/[^\p{L}\p{N} ._-]/gu, ' ').replace(/ +/g, ' ').trim() || 'Page'}.html`;
const saveLink = ({ page, title }) => `<a class="tool-button" href="${escape(pageUrl(page, { save: true }))}" download="${escape(fileName(title))}" aria-label="Save as a file" title="Save as a file">${icon('save')}</a>`;

function openPage(item, talk) {
  const bar = make(`<div class="sheet-bar"><b id="dialog-title">${escape(item.title)}</b>${saveLink(item)}
    <button class="tool-button" data-do="close" aria-label="Close" title="Close">${icon('close')}</button></div>`);
  showDialog('', bar, make(pageFrame(item, talk)));
  $('#dialog').classList.add('wide');
}

/**
 * Opens a link of a page in the browser, after your click in that page. A script can also ask for this.
 * If the address is not in the page itself, you see it first.
 */
async function openLink(frame, url) {
  const { page } = frame.dataset;
  if (!url.startsWith('https://') && !url.startsWith('http://')) return;
  if (!navigator.userActivation.isActive || document.activeElement !== frame) return;
  const text = await fetch(pageUrl(page)).then((answer) => answer.text(), () => '');
  const links = $$('a[href]', new DOMParser().parseFromString(text, 'text/html')).map((link) => link.href);
  if (links.includes(url) || await confirmed('Open this address?', url, 'Open')) window.open(url, '_blank', 'noopener');
}

/** Puts the answers of a form in the text box. You send them yourself, because a script can also ask for this. */
function takeAnswer(talk, text) {
  if ($('#dialog').open) $('#dialog').close();
  const box = $(talk === GENERAL ? '#general .composer textarea' : `.composer[data-adds="${CSS.escape(talk)}"] textarea`);
  if (!box) return;
  box.value = [box.value.trim(), text.trim().slice(0, 10_000)].filter(Boolean).join('\n');
  box.dispatchEvent(new Event('input'));
  box.focus();
  toast('Your answers are in the text box. Press Enter to send them.');
}

addEventListener('message', ({ source, data }) => {
  const frame = $$('iframe[data-page]').find((one) => one.contentWindow === source);
  if (!frame || !data) return;
  const { page } = frame.dataset;
  if (data.page === 'link') openLink(frame, String(data.url));
  if (data.page === 'answer' && document.activeElement === frame && navigator.userActivation.isActive) takeAnswer(frame.dataset.talk, String(data.text));
  // Only the page that you click in can ask for a file, and Explorer never starts it.
  if (data.page === 'file' && document.activeElement === frame) {
    const talk = frame.closest('[data-files]')?.dataset.files ?? open.id;
    if (talk) reveal(talk, String(data.path));
  }
  if (data.page === 'height' && data.height > 0 && !frame.closest('#dialog')) {
    const body = frame.closest('.body, #body');
    const follow = body && atEnd(body);
    heights.set(page, Math.min(Math.ceil(data.height), 20_000));
    frame.style.setProperty('--high', `${heights.get(page)}px`);
    if (follow) toEnd(body);
  }
});

/** The title of a step. A file in it can become a link. */
const stepTitle = (title) => {
  const [, verb, path] = title.match(/^(Reads|Writes|Edits|Lists|Looks at the changes in) (.+)$/) ?? [];
  return path && !/^the /.test(path) ? `${verb} <span data-file="${escape(path)}">${escape(path)}</span>` : escape(title);
};

const stepIcon = (title) => ([
  [/^(Commits:|Pushes the|Pulls the|Fetches the|Makes the branch|Goes to the branch|Looks at the (Git|changes))/, 'branch'], [/^Looks at the (pipelines|log of job)/, 'bolt'],
  [/^Reads (?!the last answer)/, 'file'], [/^(Writes a note)/, 'note'], [/^(Writes|Edits)/, 'pencil'], [/^Runs/, 'terminal'],
  [/^(Looks at the agents|Reads the last answer|Gives|Changes|Adds the agent|Stops|Removes)/, 'people'], [/^(Searches the web|Opens)/, 'globe'], [/^(Searches|Finds)/, 'search'], [/^Lists/, 'folder'], [/^Starts a helper/, 'people'],
].find(([test]) => test.test(title))?.[1] ?? 'tool');

const authorOf = (item) => ({ user: 'you', info: 'system', switch: 'system' }[item.kind] ?? 'agent');

/** The model that wrote an item. A later change of the engine tells which one it was before. */
const writerOf = (items, at, desk) => items.slice(at).find(({ kind }) => kind === 'switch') ?? desk;

/** The nodes of one item: a line with the date when a new day starts, and the item. */
function itemNodes(talk, items, at) {
  const [item, before] = [items[at], items[at - 1]];
  const desk = deskOf(talk.id);
  const author = authorOf(item);
  const newDay = !before || dayOf(before.at) !== dayOf(item.at);
  const first = author !== 'system' && (newDay || authorOf(before) !== author || item.at - before.at > 7 * 60_000);
  const node = make(`<div class="item ${item.kind} ${first ? 'first' : ''}" data-item="${item.id}"></div>`);
  if (author === 'system') node.innerHTML = `<span class="sign-icon">${icon('info')}</span>`;
  else if (!first) node.innerHTML = `<time class="gutter">${clock.format(item.at)}</time>`;
  else if (author === 'you') node.innerHTML = `<span class="avatar you">${YOU}</span>`;
  else node.innerHTML = `<span class="avatar">${face(desk.look)}</span>`;
  const content = make('<div></div>');
  if (first) {
    content.append(make(`<div class="head-line"${author === 'you' ? ' style="--name:var(--strong)"' : ''}><b>${author === 'you' ? 'You' : escape(desk.name)}</b>${author === 'agent' ? modelBadge(writerOf(items, at, desk)) : ''}<time datetime="${new Date(item.at).toISOString()}">${when(item.at)}</time></div>`));
  }
  content.append(...itemContent(item, desk, node));
  node.append(content);
  if (item.kind === 'say') node.append(sayActions(talk, desk, item));
  return newDay && talk === open ? [make(`<div class="day">${date.format(item.at)}</div>`), node] : [node];
}

function itemContent(item, desk, node) {
  const part = (html) => [...make(`<div>${html}</div>`).children];
  if (item.kind === 'user') {
    const label = { queued: 'Waits until the current work is done', skipped: 'Not sent, because you stopped the work' }[item.delivery];
    if (item.delivery) node.classList.add(item.delivery);
    return part(`${item.origin === 'timer' ? `<div class="reply">${icon('timer')}From the timer</div>` : ''}${item.origin === 'lead' ? `<div class="reply">${icon('people')}Task from ${escape(office.general.name)}, with your approval</div>` : item.from ? `<div class="reply">${icon('share')}Note from ${escape(item.from === 'You' ? 'you' : item.from)}</div>` : ''}
      ${item.text ? `<div class="words">${escape(item.text)}</div>` : ''}${item.files ? '<div class="added"></div>' : ''}${label ? `<small class="state">${label}</small>` : ''}`)
      .map((one) => (one.matches('.added') ? addedFiles(item.files, desk.id) : one));
  }
  if (item.kind === 'page') {
    // The general chat is small, so it only shows a button.
    if (desk.id === GENERAL) {
      const button = make(`<button class="button sheet-button">${icon('file')}<span>${escape(item.title)}</span></button>`);
      button.onclick = () => openPage(item, desk.id);
      return [button];
    }
    // Without a frame around it, because it is a part of the answer.
    const sheet = make(`<div class="sheet">${pageFrame(item, desk.id)}<div class="sheet-line"><small>${escape(item.title)}</small>${saveLink(item)}
      <button class="tool-button" data-do="larger" aria-label="Make larger" title="Make larger">${icon('larger')}</button></div></div>`);
    if (heights.has(item.page)) $('iframe', sheet).style.setProperty('--high', `${heights.get(item.page)}px`);
    $('[data-do=larger]', sheet).onclick = () => openPage(item, desk.id);
    return [sheet];
  }
  if (item.kind === 'say') return part(`<div class="text">${markdown(item.text)}</div>`);
  if (item.kind === 'think') {
    return part(`<details class="step"><summary>${icon('thought')}<span>Thoughts</span></summary><div><div class="text">${markdown(item.text)}</div></div></details>`);
  }
  if (item.kind === 'tool') {
    const state = item.ok === null ? 'running' : item.ok ? 'good' : 'bad';
    return part(`<details class="step ${state}"><summary>${icon(stepIcon(item.title))}<span>${stepTitle(item.title)}${item.ok === false ? ' (failed)' : ''}</span></summary>
      <div>${showPreview(item.preview)}${item.output ? `<pre>${escape(item.output)}</pre>` : ''}</div></details>`);
  }
  if (item.kind === 'ask' && item.answer) {
    const [result, sign] = { yes: ['You allowed this', 'hand'], always: ['You allowed this from now on', 'hand'], no: ['You said no', 'close'], gone: ['No answer', 'info'] }[item.answer];
    return part(`<div class="system">${icon(sign)}<span>${result}: ${escape(item.title)}</span></div>`);
  }
  if (item.kind === 'ask') {
    const always = { command: 'Allow this command from now on', page: 'Allow this site from now on', search: 'Allow all searches from now on' }[item.preview?.type] ?? 'Allow from now on';
    const card = make(`<div class="card"><h4>Can I do this?<small>${stepTitle(item.title)}</small></h4>${showPreview(item.preview)}
      <div class="row"><button class="button good small" data-answer="yes">Allow</button>
      ${item.always ? `<button class="button small" data-answer="always" title="Until you start a new conversation">${always}</button>` : ''}
      <button class="button bad small" data-answer="no">No</button></div></div>`);
    $$('[data-answer]', card).forEach((b) => {
      b.onclick = () => attempt(() => api(`/api/desks/${desk.id}/answer`, { item: item.id, answer: b.dataset.answer }));
    });
    return [card];
  }
  if (item.kind === 'changes') return [changesLine(item, desk)];
  if (item.kind === 'limit') return [limitCard(item, desk)];
  if (item.kind === 'error') {
    const card = make(`<div class="card error">${escape(item.text)}</div>`);
    const engine = Object.keys(LOGINS).find((id) => item.text.startsWith(`You are not signed in to ${LOGINS[id].name}.`));
    if (engine) {
      const { name, steps } = LOGINS[engine];
      const button = make(`<button class="button small">Sign in to ${name}</button>`);
      button.onclick = async () => {
        button.disabled = true;
        button.textContent = steps;
        const state = await attempt(() => signIn(engine));
        button.disabled = false;
        button.textContent = `Sign in to ${name}`;
        if (state) toast(state.signedIn ? 'You are signed in. Send your message again.' : state.problem ?? 'You are not signed in yet.');
      };
      card.append(make('<div class="row"></div>'));
      card.lastElementChild.append(button);
    }
    return [card];
  }
  return part(`<div class="system"><span>${escape(item.text)}</span></div>`);
}

// Limits

/** The models of other engines that can go on, the best one first. */
async function otherModels(desk) {
  const now = Date.now();
  const isFull = (engine) => (engine === 'claude' ? office.limit >= 1 : engine === 'openai' && office.chatgpt.some(({ used, resets }) => used >= 1 && resets > now));
  const engines = ['claude', 'openai', 'copilot'].filter((engine) => engine !== desk.engine && !(engine === 'copilot' && desk.id === GENERAL));
  await Promise.all([loadModels(), ...engines.filter((engine) => LOGINS[engine]).map((engine) => loadLogin(engine))]);
  const agents = [...office.desks, office.general];
  // A model that you use already is a good choice.
  const used = (engine, all) => agents.find((d) => d.engine === engine && (!all || all.includes(d.model)))?.model;
  const found = engines.filter((engine) => (engine === 'claude' ? models.claude : models[engine]?.signedIn))
    .map((engine) => ({ engine, model: used(engine) ?? (engine === 'claude' ? 'default' : 'auto') }));
  const local = desk.engine === 'ollama' ? [] : models.ollama.filter(({ tools }) => tools).map(({ name }) => name);
  if (local.length) found.push({ engine: 'ollama', model: used('ollama', local) ?? local[0] });
  // The office can have an old number for a limit, so a full one stays in the list.
  return found.sort((a, b) => isFull(a.engine) - isFull(b.engine)).slice(0, 3);
}

/** The error at a limit, with the models that can go on with the conversation. */
function limitCard(item, desk) {
  const card = make(`<div class="card error"><div>${escape(item.text)}</div></div>`);
  const talk = desk.id === GENERAL ? general : open;
  const after = talk.items.slice(talk.items.findIndex(({ id }) => id === item.id) + 1);
  if (after.some(({ kind }) => ['user', 'say', 'tool', 'page', 'limit'].includes(kind))) return card;
  const box = make(`<div class="go-on" role="status"><div class="note-line">${MARCH}<span>Looks which other models you have</span></div></div>`);
  card.append(box);
  otherModels(desk).then((list) => {
    const row = make('<div class="row"></div>');
    const buttons = list.map((other, n) => {
      const button = make(`<button class="button small${n ? '' : ' main'}">${logo(other)}Continue with ${escape(modelName(other))}</button>`);
      button.title = companyOf(other.engine) ? `This conversation then goes to ${companyOf(other.engine)}.` : 'This model runs on your computer.';
      button.onclick = async () => {
        buttons.forEach((b) => { b.disabled = true; });
        await attempt(() => api(`/api/desks/${desk.id}/continue`, other));
        buttons.forEach((b) => { b.disabled = false; });
      };
      return button;
    });
    const more = make('<button class="button small">Choose a model</button>');
    more.onclick = () => (desk.id === GENERAL ? openSettings('general') : chooseModel());
    row.append(...buttons, more);
    const body = bodyOf(talk);
    const follow = body && atEnd(body);
    box.replaceChildren(make(`<small>${list.length ? 'Another model can go on. It gets the conversation until now.' : 'You have no other model at this moment.'}</small>`), row);
    if (follow) toEnd(body);
  });
  return card;
}

// Undo

const fileLine = ({ path, kind }) => `<div class="file-line"><span class="kind ${kind}">${kind}</span><span data-file="${escape(path)}">${escape(path)}</span></div>`;
const andMore = (all, shown) => (all > shown ? `<p class="hint">And ${all - shown} more.</p>` : '');

/** The files that a task changed, with the button that puts them back. */
function changesLine(item, desk) {
  const back = item.state === 'undone';
  const line = make(`<div class="changes-line"><details class="step"><summary>${icon(back ? 'undo' : 'pencil')}<span>${count(item.count, 'file')} ${back ? 'put back' : 'changed'}</span></summary>
    <div class="file-list">${item.files.map(fileLine).join('')}${andMore(item.count, item.files.length)}</div></details></div>`);
  if (item.state !== 'old') {
    const eye = make(`<button class="button small" data-do="look" title="Show the lines that changed">${icon('eye')}Look</button>`);
    eye.onclick = async () => {
      eye.disabled = true;
      await attempt(() => lookAt(item, desk.id, () => undoTask(item, desk.id, !back)));
      eye.disabled = false;
    };
    const button = make(`<button class="button small" data-do="undo" title="${back ? 'Put the changes of this task back again' : 'Put the files back as they were before this task'}">${icon(back ? 'redo' : 'undo')}${back ? 'Redo' : 'Undo'}</button>`);
    button.onclick = async () => {
      button.disabled = true;
      await attempt(() => undoTask(item, desk.id, !back));
      button.disabled = false;
    };
    line.append(eye, button);
  }
  return line;
}

async function undoTask(item, id, undone) {
  const ask = { item: item.id, undone };
  const plan = await api(`/api/desks/${id}/undo`, { ...ask, check: true });
  const word = undone ? 'Undo' : 'Redo';
  const list = make(`<div class="undo">${item.task ? `<p class="hint task-words">${escape(item.task)}</p>` : ''}
    ${plan.count ? `<div class="file-list">${plan.files.map(fileLine).join('')}${andMore(plan.count, plan.files.length)}</div>` : ''}
    ${plan.stayCount ? `<p>${plan.stayCount === 1 ? 'This file changed' : 'These files changed'} after the task, or the office can't read ${plan.stayCount === 1 ? 'it. It stays as it is' : 'them. They stay as they are'}:</p>
      <div class="file-list">${plan.stay.map((path) => fileLine({ path, kind: 'stays' })).join('')}${andMore(plan.stayCount, plan.stay.length)}</div>` : ''}
    ${!plan.count && !plan.stayCount ? `<p>The files are ${undone ? 'as they were before the task' : 'as they were after the task'} already.</p>` : ''}
    ${plan.notes.map((note) => `<p class="warning">${icon('info')}<span>${escape(note)}</span></p>`).join('')}
    <div class="row">${plan.count || !plan.stayCount ? `<button class="button main" data-yes>${word}</button>` : ''}<button class="button" data-do="close">${plan.count || !plan.stayCount ? 'Cancel' : 'Close'}</button></div></div>`);
  const yes = $('[data-yes]', list);
  if (yes) yes.onclick = () => attempt(async () => {
    yes.disabled = true;
    try {
      const { count: done, failed } = await api(`/api/desks/${id}/undo`, ask);
      $('#dialog').close();
      toast(failed.length ? `${count(failed.length, 'file')} did not change, because another program uses it or something is in its place: ${failed.slice(0, 5).join(', ')}`
        : `${count(done, 'file')} ${undone ? 'put back' : 'changed again'}.`);
    } finally {
      yes.disabled = false;
    }
  });
  showDialog(undone ? 'Undo this task?' : 'Do the changes again?', list);
}

function sayActions(talk, desk, item) {
  const bar = make(`<div class="actions"><button class="tool-button" data-do="copy" aria-label="Copy" title="Copy">${icon('copy')}</button>
    ${talk === open && office.desks.length > 1 ? `<button class="tool-button" data-do="pass" aria-label="Pass to another agent" title="Pass to another agent">${icon('share')}</button>` : ''}</div>`);
  $('[data-do=copy]', bar).onclick = () => attempt(async () => {
    await navigator.clipboard.writeText(item.text);
    toast('Copied.');
  });
  const pass = $('[data-do=pass]', bar);
  if (pass) pass.onclick = () => passNote(desk, item.text);
  return bar;
}

// Notes

function passNote(from, text) {
  const others = office.desks.filter((d) => d.id !== from.id);
  const form = make(`<form><label class="field"><span>To</span><select name="to">${others.map((d) => `<option value="${escape(d.id)}">${escape(d.name)} (${escape(modelName(d))})</option>`).join('')}</select></label>
    <label class="field"><span>Note</span><textarea name="text" rows="9">${escape(text)}</textarea></label>
    <p class="warning"></p>
    <p class="hint">The note waits with that agent. The agent reads it only after you give it.</p>
    <div class="row"><button class="button main">Pass the note</button><button type="button" class="button" data-do="close">Cancel</button></div></form>`);
  const warn = () => {
    $('.warning', form).textContent = from.engine === 'ollama' && companyOf(deskOf(form.to.value)?.engine)
      ? `This text is from a local agent. After you give the note, it goes to ${companyOf(deskOf(form.to.value).engine)}.` : '';
  };
  form.to.onchange = warn;
  warn();
  form.onsubmit = (event) => {
    event.preventDefault();
    attempt(async () => {
      const { name } = await api('/api/notes', { from: from.id, to: form.to.value, text: form.text.value });
      $('#dialog').close();
      toast(`The note waits with ${name}.`);
    });
  };
  showDialog('Pass a note', form);
}

const nothing = (sign, title, text) => make(`<div class="nothing">${icon(sign)}<h3>${escape(title)}</h3><p>${escape(text)}</p></div>`);

function drawNotes() {
  const desk = deskOf(open.id);
  const body = $('#body');
  if (!desk.tray.length) {
    body.replaceChildren(nothing('note', 'No notes', `A note from another agent waits here until you give it to ${desk.name}.`));
    return;
  }
  const page = make('<div class="page"></div>');
  page.append(...desk.tray.map((note) => {
    const crosses = note.engine === 'ollama' && companyOf(desk.engine);
    const node = make(`<section class="paper"><header><b>From ${escape(note.from)}</b><time>${when(note.at)}</time></header>
      <div class="text">${markdown(note.text)}</div>
      ${crosses ? `<p class="warning">${icon('warning')}This text is from a local agent. If you give the note, it goes to ${crosses}.</p>` : ''}
      <div class="row"><button class="button good small" data-give="yes">Give to ${escape(desk.name)}</button>
      <button class="button small" data-give="no">Throw away</button></div></section>`);
    $$('[data-give]', node).forEach((b) => {
      b.onclick = () => attempt(async () => {
        const give = b.dataset.give === 'yes';
        await api(`/api/desks/${desk.id}/notes/${note.id}`, { give });
        if (give) {
          open.tab = 'talk';
          drawTab();
        }
      });
    });
    return node;
  }));
  body.replaceChildren(page);
}

// Tasks

function drawTasks() {
  const desk = deskOf(open.id);
  const body = $('#body');
  const typed = $('[name=task]', body)?.value ?? '';
  const typing = document.activeElement?.name === 'task';
  const save = (tasks) => attempt(() => api(`/api/desks/${desk.id}/tasks`, tasks));
  const page = make('<div class="page"></div>');
  if (desk.tasks.length) {
    page.append(make(`<ul class="tasks">${desk.tasks.map((task) => `<li class="${escape(task.state)}" data-task="${escape(task.id)}">
      <input type="checkbox" aria-label="Done" ${task.state === 'done' ? 'checked' : ''}>
      <span>${task.state === 'doing' ? '<em>Started</em>' : ''}${escape(task.text)}</span>
      ${task.state === 'todo' ? `<button class="button small" data-do="start">${desk.status === 'idle' ? 'Start' : 'Start next'}</button>` : ''}
      <button class="tool-button" data-do="remove" aria-label="Remove this task" title="Remove this task">${icon('trash')}</button></li>`).join('')}</ul>`));
  } else page.append(nothing('tasks', 'No tasks yet', `Write down what ${desk.name} must do. Start a task when you want.`));
  const form = make(`<form><label class="field"><span>New task</span><textarea name="task" rows="2" placeholder="For example: Add a test for an empty cart"></textarea></label>
    <div class="row"><button class="button main">Add the task</button></div></form>`);
  page.append(form);
  for (const row of $$('[data-task]', page)) {
    const task = desk.tasks.find((t) => t.id === row.dataset.task);
    $('input', row).onchange = (event) => save(desk.tasks.map((t) => (t === task ? { ...t, state: event.target.checked ? 'done' : 'todo' } : t)));
    $('[data-do=remove]', row).onclick = () => save(desk.tasks.filter((t) => t !== task));
    const start = $('[data-do=start]', row);
    if (start) {
      start.onclick = () => attempt(async () => {
        await api(`/api/desks/${desk.id}/send`, { text: task.text, task: task.id });
        open.tab = 'talk';
        drawTab();
      });
    }
  }
  form.task.value = typed;
  form.task.onkeydown = (event) => {
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault();
      form.requestSubmit();
    }
  };
  form.onsubmit = (event) => {
    event.preventDefault();
    const text = form.task.value.trim();
    if (!text) return;
    form.task.value = '';
    save([...desk.tasks, { id: crypto.randomUUID(), text, state: 'todo' }]);
  };
  body.replaceChildren(page);
  if (typing || !desk.tasks.length) form.task.focus();
}

const openSettings = (start) => officeForm({ light: drawLight, hasTalk: () => general.items.length > 0, start });

$('#home button').innerHTML = icon('overview');
$('#add').innerHTML = icon('plus');
$('#settings').innerHTML = icon('gear');
$('#general [data-do=fresh]').innerHTML = icon('pencil');
$('#general [data-do=hide]').innerHTML = icon('down');
$('#general [data-do=hide]').onclick = () => {
  showRecent(false);
  $('#general textarea').focus();
};
$('#general [data-do=fresh]').onclick = async () => {
  if (!general.items.length) return;
  if (!await confirmed('Start a new conversation?', `${office.general.name} forgets this conversation. It goes to the archive. Your agents stay as they are.`, 'Start a new one')) return;
  attempt(() => api(`/api/desks/${GENERAL}/fresh`));
};
document.addEventListener('filled', (event) => markFiles(open.id, event.target));
$('#home button').onclick = goHome;
$('#add').onclick = () => newAgent();
$('#settings').onclick = () => openSettings();
/** Work that was done while you looked at another program is no longer news when you come back. */
addEventListener('focus', () => {
  const desk = deskOf(open.id);
  if (desk?.git && open.tab === 'git') refreshGit(desk.id, $('#body'), () => goTo('talk'));
  if (!desk || open.tab !== 'talk' || !finished.delete(desk.id)) return;
  drawFace(desk);
  drawTile(desk);
  drawPeople();
  drawSide();
});
addEventListener('keydown', (event) => {
  if ($('#dialog').open) return;
  if (event.key === 'Escape' && open.id) goHome();
  const desk = event.altKey && !event.ctrlKey && office.desks[Number(event.key) - 1];
  if (desk) {
    event.preventDefault();
    openDesk(desk.id);
  }
});
