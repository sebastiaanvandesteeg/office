// What the parts of the window share: the state of the office, the server, and small helpers.

export const $ = (query, root = document) => root.querySelector(query);
export const $$ = (query, root = document) => [...root.querySelectorAll(query)];
export const make = (html) => {
  const box = document.createElement('template');
  box.innerHTML = html.trim();
  return box.content.firstElementChild;
};

export const GENERAL = 'general';
/** The last state that the server sent. When it changes, the window gets the event "office". */
export const office = { desks: [], general: null, settings: {}, accounts: [], limit: null, chatgpt: [] };
export const deskOf = (id) => (id === GENERAL ? office.general : office.desks.find((d) => d.id === id));

// Server

export async function api(path, body, method = 'POST') {
  const response = await fetch(path, {
    method,
    headers: { 'content-type': 'application/json' },
    body: method === 'GET' ? undefined : JSON.stringify(body ?? {}),
  });
  const answer = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(answer.error ?? 'The office did not accept this.');
  return answer;
}

let toastTimer;
export function toast(text, keep = false) {
  $('#toast').textContent = text;
  clearTimeout(toastTimer);
  if (text && !keep) toastTimer = setTimeout(() => toast(''), 6000);
}

export const problemText = (problem) => (problem instanceof TypeError ? 'The office does not answer. Start it again.' : problem.message);

/** Runs an action of a button, and shows the problem when it fails. */
export const attempt = async (work) => {
  try {
    return await work();
  } catch (problem) {
    toast(problemText(problem));
  }
};

// Models

export const models = { ollama: [], problem: null, claude: true, copilot: null, openai: null };
export const CLAUDE_MODELS = [
  ['default', 'Your Claude Code default'], ['opus', 'Opus'], ['sonnet', 'Sonnet'], ['haiku', 'Haiku'], ['fable', 'Fable'],
];

export async function loadModels() {
  Object.assign(models, await api('/api/models', null, 'GET').catch(() => ({})));
}

/** The engines with their own program and login. "steps" tells what happens when you sign in. */
export const LOGINS = {
  copilot: { program: 'Copilot', name: 'GitHub Copilot', steps: 'A window of Copilot opens. Do the steps in that window, then come back here.' },
  openai: { program: 'Codex', name: 'OpenAI', steps: 'Your browser opens the login of ChatGPT. Do the steps there, then come back here.' },
};

/** Asks an engine for your login and the models. This takes some seconds, so the answer stays for a while. */
const asked = {};
export function loadLogin(engine, again = false) {
  if (again || Date.now() - (asked[engine]?.at ?? 0) > 5 * 60_000) {
    const answer = api(`/api/logins/${engine}`).catch((problem) => ({ installed: true, signedIn: false, models: [], problem: problemText(problem) }));
    asked[engine] = { at: Date.now(), answer: answer.then((state) => { models[engine] = state; return state; }) };
  }
  return asked[engine].answer;
}

/** Opens the login of an engine, and waits until you did it. */
export async function signIn(engine) {
  const state = await api(`/api/logins/${engine}/open`);
  models[engine] = state;
  asked[engine] = { at: Date.now(), answer: Promise.resolve(state) };
  return state;
}

/** The company that gets a conversation. A local model has none. */
export const companyOf = (engine) => ({ claude: 'Anthropic', copilot: 'GitHub', openai: 'OpenAI' }[engine]);
export const engineName = (engine) => ({ claude: 'Claude', copilot: 'GitHub Copilot', openai: 'OpenAI' }[engine] ?? 'This computer');

export function modelName({ engine, model }) {
  if (engine === 'claude') return model === 'default' ? 'Claude' : `Claude ${CLAUDE_MODELS.find(([id]) => id === model)?.[1] ?? model}`;
  if (LOGINS[engine]) {
    const maker = engine === 'copilot' ? 'Copilot' : 'OpenAI';
    return !model || model === 'auto' ? maker : `${maker} ${models[engine]?.models.find(({ id }) => id === model)?.name ?? model}`;
  }
  return model;
}

/** An agent with a local model that can also use the internet. */
export const goesOnline = (desk) => desk.engine === 'ollama' && desk.internet;

// Words

export const folderName = (path) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
export const count = (n, one, more = `${one}s`) => `${n} ${n === 1 ? one : more}`;
export const ACCESS = {
  read: 'Reads files, changes nothing', ask: 'Asks before each change', edit: 'Changes files, asks for commands',
  all: 'Approves everything',
};
export const DAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'];
const listed = new Intl.ListFormat('en', { type: 'conjunction' });

/** The moments of a timer in words. */
export function momentsOf({ kind, minutes, times, days }) {
  if (kind === 'every') {
    const [size, unit] = [[1440, 'day'], [60, 'hour'], [1, 'minute']].find(([one]) => minutes % one === 0);
    return minutes === size ? `Every ${unit}` : `Every ${minutes / size} ${unit}s`;
  }
  const on = { '0,1,2,3,4,5,6': 'Every day', '0,1,2,3,4': 'Monday to Friday' }[days] ?? listed.format(days.map((day) => DAYS[day]));
  return `${on} at ${listed.format(times)}`;
}

export const clock = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit' });
export const date = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'long', year: 'numeric' });
export function when(at) {
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / 864e5);
  return days < 2 ? `${days ? 'Yesterday' : 'Today'} at ${clock.format(at)}` : `${date.format(at)} ${clock.format(at)}`;
}

/** The day and the time of a moment in the next days, such as "Monday at 08:25". */
const weekday = new Intl.DateTimeFormat('en', { weekday: 'long' });
export function soon(at) {
  const days = Math.round((new Date(at).setHours(0, 0, 0, 0) - new Date().setHours(0, 0, 0, 0)) / 864e5);
  const day = days <= 0 ? 'today' : days === 1 ? 'tomorrow' : days < 7 ? weekday.format(at) : date.format(at);
  return `${day} at ${clock.format(at)}`;
}

export const isHex = (text) => /^#[0-9a-f]{6}$/i.test(text ?? '');
export const MARCH = '<span class="march"><i></i><i></i><i></i><i></i></span>';

// Dialogs

export function showDialog(title, ...content) {
  const dialog = $('#dialog');
  dialog.className = '';
  dialog.setAttribute('aria-labelledby', 'dialog-title');
  const heading = title ? [make('<h2 id="dialog-title"></h2>')] : [];
  heading.forEach((node) => { node.textContent = title; });
  dialog.replaceChildren(...heading, ...content);
  $$('[data-do=close]', dialog).forEach((b) => { b.onclick = () => dialog.close(); });
  dialog.showModal();
}

export const confirmed = (title, about, label) => new Promise((answer) => {
  const content = make('<div><p></p><div class="row"><button class="button main" data-yes></button><button class="button" data-do="close">Cancel</button></div></div>');
  $('p', content).textContent = about;
  $('[data-yes]', content).textContent = label;
  let yes = false;
  $('[data-yes]', content).onclick = () => {
    yes = true;
    $('#dialog').close();
  };
  $('#dialog').addEventListener('close', () => answer(yes), { once: true });
  showDialog(title, content);
});
