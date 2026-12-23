// The repository of an agent: branches, changes, commits and pipelines. And the accounts that read them.

import { $, $$, MARCH, api, attempt, count, deskOf, make, office, problemText, toast, when } from './base.js';
import { icon } from './icons.js';
import { logoOf } from './logos.js';
import { escape } from './text.js';

export const PROVIDERS = { gitlab: 'GitLab', azure: 'Azure DevOps', github: 'GitHub' };
const STATES = {
  running: ['Runs', ''], waiting: ['Waits', 'timer'], good: ['Passed', 'check'], bad: ['Failed', 'close'], stopped: ['Stopped', 'stop'],
};
const link = (url, html, more = '') => (/^https?:\/\//.test(url) ? `<a href="${escape(url)}" target="_blank" rel="noreferrer noopener" ${more}>${html}</a>` : html);

/** The state of a pipeline or a job: a sign and a word. */
export const stateSign = (state) => `<span class="state-sign ${state}">${STATES[state][1] ? icon(STATES[state][1]) : MARCH}</span>`;
export const stateWord = (state) => STATES[state][0];

/** The small sign on the tile of an agent. A click opens the pipeline in the browser. */
export function tileSign({ git }) {
  if (!git?.pipeline) return '';
  const { name, state, url } = git.pipeline;
  const text = `${name}, branch ${git.branch}: ${stateWord(state).toLowerCase()}`;
  return link(url, stateSign(state), `class="pipe-sign" title="${escape(text)}" aria-label="${escape(text)}" draggable="false"`);
}

/** The lines about the repository in the sidebar. */
export function gitFacts({ git }) {
  if (!git) return '';
  const { place, branch, detached, changes, ahead, behind, pipeline } = git;
  const more = [changes && count(changes, 'change'), ahead && `${ahead} to push`, behind && `${behind} to pull`].filter(Boolean).join(', ');
  return `${place ? `<div title="${escape(place.host)}">${logoOf(place.provider)}<span>${escape(place.path)}</span></div>` : ''}
    <button data-go="git" title="Show the repository">${icon('branch')}<span>${escape(detached ? `Commit ${branch}` : branch || 'No commit yet')}${more ? `<small>${more}</small>` : ''}</span></button>
    ${pipeline ? `<button data-go="git" title="Show the pipelines">${stateSign(pipeline.state)}<span>${escape(pipeline.name)}<small>${stateWord(pipeline.state)}</small></span></button>` : ''}`;
}

// Accounts

/** The page on which you make an access token. */
const tokenPage = {
  gitlab: (host) => `https://${host || 'gitlab.com'}/-/user_settings/personal_access_tokens?name=The+Office&scopes=read_api`,
  github: (host) => `https://${host || 'github.com'}/settings/personal-access-tokens/new?name=The+Office&actions=read&pull_requests=read`,
  azure: (host) => `https://dev.azure.com/${host.replace(/^dev\.azure\.com\//, '')}/_usersSettings/tokens`,
};
const tokenNeeds = {
  gitlab: 'The token needs the scope read_api.', github: 'The token needs the permissions Actions (Read) and Pull requests (Read) for your repositories.',
  azure: 'The token needs the scopes Build (Read) and Code (Read).',
};

/** The fields to connect an account. It stands in other forms, so it is no form itself. */
export function connectBox({ provider, host = '', done, cancel }) {
  const box = make(`<div class="connect">
    ${provider ? '' : `<div class="makers">${Object.entries(PROVIDERS).map(([id, name], n) => `<label class="choice maker"><input type="radio" name="provider-choice" value="${id}" ${n ? '' : 'checked'}>${logoOf(id)}<span>${name}</span></label>`).join('')}</div>`}
    <label class="field" data-part="host"><span></span><input data-host value="${escape(host)}" autocomplete="off" spellcheck="false"></label>
    <div class="pair">
      <label class="choice"><input type="radio" name="login-choice" value="git">${icon('globe')}<span>Sign in with Git<small>Opens the login of the server.</small></span></label>
      <label class="choice"><input type="radio" name="login-choice" value="token">${icon('key')}<span>Access token<small>You make it on the server.</small></span></label></div>
    <div class="field" data-part="token"><div class="path"><input type="password" data-token autocomplete="off" aria-label="Access token" placeholder="Paste the access token here">
      <button type="button" class="button" data-do="page">${icon('out')}Make a token</button></div><small></small></div>
    <p class="wrong" role="alert"></p>
    <div class="row"><button type="button" class="button main" data-do="connect">${icon('plug')}<span>Connect</span></button>
      ${cancel ? '<button type="button" class="button" data-do="cancel">Cancel</button>' : ''}</div></div>`);
  const choice = () => provider ?? $('[name=provider-choice]:checked', box).value;
  const login = () => $('[name=login-choice]:checked', box).value;
  const [hostField, tokenField] = [$('[data-host]', box), $('[data-token]', box)];
  const draw = () => {
    const now = choice();
    $('[data-part=host]', box).hidden = Boolean(host);
    $('[data-part=host] span', box).textContent = now === 'azure' ? 'Organization' : 'Server';
    hostField.placeholder = { azure: 'For example: moba', gitlab: 'gitlab.com', github: 'github.com' }[now];
    $('[data-part=token]', box).hidden = login() !== 'token';
    $('[data-part=token] small', box).textContent = `${tokenNeeds[now]} The office keeps it in the Credential Manager of Windows.`;
  };
  // The login of Git for a GitLab server often has no permission to read pipelines.
  const start = () => { $(`[name=login-choice][value=${choice() === 'gitlab' ? 'token' : 'git'}]`, box).checked = true; };
  box.onchange = (event) => {
    if (event.target.name === 'provider-choice') start();
    draw();
  };
  const connect = async () => {
    const button = $('[data-do=connect]', box);
    if (button.disabled) return;
    const token = login() === 'token';
    const wrong = $('.wrong', box);
    wrong.textContent = token && !tokenField.value.trim() ? 'Paste the access token first.' : '';
    if (wrong.textContent) return;
    button.disabled = true;
    $('span', button).textContent = token ? 'Asks the server' : 'Waits for your login';
    try {
      const account = await api('/api/accounts', { provider: choice(), host: hostField.value, token: token ? tokenField.value : '' });
      if (!office.accounts.some(({ id }) => id === account.id)) office.accounts.push(account);
      toast(`Connected to ${account.host} as ${account.name}.`);
      done(account);
    } catch (problem) {
      wrong.textContent = problemText(problem);
    }
    button.disabled = false;
    $('span', button).textContent = 'Connect';
  };
  $('[data-do=connect]', box).onclick = connect;
  $('[data-do=page]', box).onclick = () => window.open(tokenPage[choice()](hostField.value.trim().replace(/^https?:\/\/|\/+$/g, '')), '_blank', 'noopener');
  if (cancel) $('[data-do=cancel]', box).onclick = cancel;
  for (const field of [hostField, tokenField]) {
    field.onkeydown = (event) => {
      if (event.key !== 'Enter') return;
      event.preventDefault();
      connect();
    };
  }
  start();
  draw();
  return box;
}

/** A line with a button that opens the fields to connect an account. */
export function connectCard(place, done) {
  const name = PROVIDERS[place.provider];
  const card = make(`<div class="note-line">${logoOf(place.provider)}<span>Connect ${name} to see the pipelines of this project.</span><button type="button" class="button small">${icon('plug')}Connect ${name}</button></div>`);
  $('button', card).onclick = () => {
    const box = connectBox({ provider: place.provider, host: place.host, done, cancel: () => box.replaceWith(card) });
    card.replaceWith(box);
  };
  return card;
}

/** The accounts of the server that has this repository. */
export const accountsFor = (place) => office.accounts.filter((a) => a.provider === place?.provider && a.host.toLowerCase() === place.host.toLowerCase());

// The page "git"

let data = null;
let shownFor = null;

export async function drawGit(id, body, talk) {
  const desk = deskOf(id);
  if (!desk.git) {
    body.replaceChildren(make(`<div class="nothing">${icon('branch')}<h3>No Git repository</h3><p>The project folder of ${escape(desk.name)} is not in a Git repository.</p></div>`));
    return;
  }
  const page = make(`<div class="page repo" data-files="${escape(id)}">
    <section data-part="top"></section><p class="wrong" role="alert"></p>
    <section data-part="pipelines"></section>
    <section><h4>${icon('pencil')}Changes <span data-count></span></h4><div data-part="changes"></div>
      <div class="commit"><textarea rows="2" aria-label="Commit message" placeholder="What does this commit change?"></textarea>
        <button class="button" data-do="commit">${icon('commit')}Commit all changes</button></div></section>
    <section><h4>${icon('commit')}Last commits</h4><div data-part="commits"></div></section></div>`);
  body.replaceChildren(page);
  const box = $('.commit textarea', page);
  box.value = messages.get(id) ?? '';
  box.oninput = () => messages.set(id, box.value);
  $('[data-do=commit]', page).onclick = async () => {
    if (await step(id, page, { do: 'commit', message: box.value }, 'The commit is ready.')) {
      messages.delete(id);
      box.value = '';
    }
  };
  if (shownFor === id && data) fill(id, page, talk);
  await refreshGit(id, body, talk);
}

const messages = new Map();

/** Gets the state again, and keeps the parts that you opened. */
export async function refreshGit(id, body, talk) {
  const page = $('.repo', body);
  if (!page) return;
  const found = await api(`/api/desks/${id}/git`, null, 'GET').catch((problem) => {
    $('.wrong', page).textContent = problemText(problem);
  });
  if (!found || !page.isConnected) return;
  [data, shownFor] = [found, id];
  fill(id, page, talk);
}

/** Does a step in the repository, and shows what Git says about it. */
async function step(id, page, what, good) {
  const wrong = $('.wrong', page);
  wrong.textContent = '';
  page.classList.add('works');
  const answer = await api(`/api/desks/${id}/git`, what).catch((problem) => { wrong.textContent = problemText(problem); });
  page.classList.remove('works');
  if (answer) toast(good);
  await refreshGit(id, page.parentElement ?? page, page.talk);
  return Boolean(answer);
}

function fill(id, page, talk) {
  page.talk = talk;
  const { look, changes, branches, commits, pipelines, newRequest } = data;
  const desk = deskOf(id);
  const busy = desk.status !== 'idle';
  drawHead(id, page, { look, branches, newRequest, busy });
  drawPipelines(id, page, { look, pipelines, talk, desk });

  $('[data-count]', page).textContent = data.count || '';
  const list = $('[data-part=changes]', page);
  const open = new Set($$('details[open]', list).map((node) => node.dataset.path));
  list.replaceChildren(...changes.map((change) => {
    const node = make(`<details data-path="${escape(change.path)}"><summary><span class="kind ${change.kind}">${change.kind}</span><span data-file="${escape(`${data.root}/${change.path}`)}">${escape(change.path)}</span></summary><pre class="change"></pre></details>`);
    node.ontoggle = () => { if (node.open) showDiff(id, node); };
    node.open = open.has(change.path);
    return node;
  }));
  if (!changes.length) list.append(make('<p class="hint">All changes are in a commit.</p>'));
  if (data.count > changes.length) list.append(make(`<p class="hint">And ${data.count - changes.length} more.</p>`));
  $('.commit', page).hidden = !changes.length;
  $('[data-do=commit]', page).disabled = busy;

  $('[data-part=commits]', page).innerHTML = commits.map(({ hash, who, at, text }) => `<div class="commit-line"><code>${escape(hash)}</code><b>${escape(text)}</b><small>${escape(who)}, ${when(at)}</small></div>`).join('') || '<p class="hint">There are no commits yet.</p>';
  page.dispatchEvent(new Event('filled', { bubbles: true }));
}

function drawHead(id, page, { look, branches, newRequest, busy }) {
  const top = $('[data-part=top]', page);
  // Do not take away the name that you type.
  if ($('[data-new]', top) && top.contains(document.activeElement)) return;
  const { place, branch, detached, upstream, ahead, behind, request } = look;
  const account = office.accounts.find((a) => a.id === look.account);
  const names = !detached && branch && !branches.includes(branch) ? [branch, ...branches] : branches;
  const state = upstream ? [ahead && `${count(ahead, 'commit')} to push`, behind && `${count(behind, 'commit')} to pull`].filter(Boolean).join(', ') || 'The same as the server'
    : place ? 'This branch is not on the server yet' : 'This repository has no server that the office knows';
  top.innerHTML = `<div class="repo-name">${logoOf(place?.provider ?? 'other')}<div><b>${place ? link(look.web, `${escape(place.path)}${icon('out')}`) : 'Git repository'}</b>
      <small>${escape(place ? place.host : 'Only on this computer')}${account ? `, as ${escape(account.name)}` : ''}</small></div></div>
    <div class="branch-bar"><label class="select">${icon('branch')}<select aria-label="Branch" ${busy ? 'disabled' : ''}>${detached || !branch ? `<option selected disabled>${escape(branch ? `Commit ${branch}` : 'No commit yet')}</option>` : ''}${names.map((name) => `<option ${name === branch && !detached ? 'selected' : ''}>${escape(name)}</option>`).join('')}</select></label>
      <button class="button" data-do="new" ${busy ? 'disabled' : ''}>${icon('plus')}New branch</button></div>
    <div class="branch-bar"><span class="sync">${state}</span>
      <button class="button small" data-do="fetch">${icon('refresh')}Fetch</button>
      <button class="button small ${behind ? 'main' : ''}" data-do="pull" ${busy || !upstream ? 'disabled' : ''}>${icon('down')}Pull</button>
      <button class="button small ${ahead || !upstream ? 'main' : ''}" data-do="push" ${detached || !branch ? 'disabled' : ''}>${icon('up')}Push</button></div>
    ${request ? `<div class="note-line">${icon('share')}<span>${link(request.url, `${escape(request.number)} ${escape(request.title)}${icon('out')}`)}</span></div>`
    : newRequest ? `<div class="note-line">${icon('share')}<span>${link(newRequest, `Ask to merge ${escape(branch)}${icon('out')}`)}</span></div>` : ''}
    ${busy ? `<p class="hint">${escape(deskOf(id).name)} works in this folder now. Some steps wait until the work is done.</p>` : ''}`;
  $('select', top).onchange = (event) => step(id, page, { do: 'switch', branch: event.target.value }, `The branch is ${event.target.value} now.`);
  $('[data-do=new]', top).onclick = () => {
    const bar = make(`<div class="branch-bar" data-new><input aria-label="Name of the new branch" placeholder="For example: feature/cart" autocomplete="off" spellcheck="false">
      <button class="button main" data-do="make">Make the branch</button><button class="button" data-do="cancel">Cancel</button></div>`);
    const name = $('input', bar);
    const run = async () => {
      if (!name.value.trim()) return;
      name.blur();
      await step(id, page, { do: 'new', branch: name.value }, `The new branch is ${name.value.trim()}.`);
    };
    $('[data-do=make]', bar).onclick = run;
    $('[data-do=cancel]', bar).onclick = () => {
      document.activeElement.blur();
      drawHead(id, page, { look, branches, newRequest, busy });
    };
    name.onkeydown = (event) => {
      if (event.key === 'Enter') run();
      if (event.key !== 'Escape') return;
      event.stopPropagation();
      $('[data-do=cancel]', bar).click();
    };
    $('.branch-bar', top).replaceWith(bar);
    name.focus();
  };
  const say = { fetch: 'You have the news of the server.', pull: 'You have the new commits.', push: 'The commits are on the server.' };
  for (const what of ['fetch', 'pull', 'push']) $(`[data-do=${what}]`, top).onclick = () => step(id, page, { do: what }, say[what]);
}

function drawPipelines(id, page, { look, pipelines, talk, desk }) {
  const box = $('[data-part=pipelines]', page);
  // The fields for your token stay while you use them.
  if ($('.connect', box) && !look.account) return;
  const open = new Set($$('details[open]', box).map((node) => node.dataset.id));
  box.replaceChildren(make(`<h4>${icon('bolt')}Pipelines</h4>`));
  const { place, account, problem } = look;
  if (!place || !PROVIDERS[place.provider]) {
    box.hidden = true;
    return;
  }
  box.hidden = false;
  if (!account) {
    if (desk.account === 'off') box.append(make('<p class="hint">This project uses no account. You can change that in the agent settings.</p>'));
    else box.append(connectCard(place, () => refreshGit(id, page.parentElement, talk)));
    return;
  }
  if (problem) box.append(make(`<p class="warning">${icon('warning')}<span>${escape(problem)}</span></p>`));
  else if (!pipelines.length) box.append(make('<p class="hint">There are no pipelines for this branch.</p>'));
  box.append(...pipelines.map((pipeline) => {
    const node = make(`<details class="pipeline" data-id="${escape(pipeline.id)}"><summary>${stateSign(pipeline.state)}<b>${escape(pipeline.name)}</b><small>${stateWord(pipeline.state)}, <code>${escape(pipeline.commit.slice(0, 8))}</code>${Date.parse(pipeline.at) ? `, ${when(Date.parse(pipeline.at))}` : ''}</small>
      ${link(pipeline.url, icon('out'), 'class="tool-button" aria-label="Open in the browser" title="Open in the browser"')}</summary><div class="jobs">${MARCH}</div></details>`);
    node.ontoggle = () => { if (node.open) showJobs(id, node, pipeline, talk); };
    node.open = open.has(pipeline.id);
    return node;
  }));
}

async function showJobs(id, node, pipeline, talk) {
  const box = $('.jobs', node);
  const jobs = await api(`/api/desks/${id}/jobs`, { pipeline: pipeline.id }).catch((problem) => problemText(problem));
  if (typeof jobs === 'string') {
    box.replaceChildren(make(`<p class="hint">${escape(jobs)}</p>`));
    return;
  }
  const stages = Map.groupBy(jobs, ({ stage }) => stage);
  box.innerHTML = [...stages].map(([stage, list]) => `<div class="stage">${stage ? `<h5>${escape(stage)}</h5>` : ''}${list.map((job) => `<div class="job-line">${stateSign(job.state)}<span>${link(job.url, escape(job.name))}<small>${stateWord(job.state)}</small></span>
    ${job.state === 'bad' && job.id ? `<button class="button small" data-job="${escape(job.id)}">Ask ${escape(deskOf(id).name)} for the cause</button>` : ''}</div>`).join('')}</div>`).join('') || '<p class="hint">There are no jobs yet.</p>';
  $$('[data-job]', box).forEach((button) => {
    const job = jobs.find((one) => one.id === button.dataset.job);
    button.onclick = () => attempt(async () => {
      await api(`/api/desks/${id}/send`, { text: `The job "${job.name}" of the pipeline "${pipeline.name}" failed. Read its log with the tool pipelines (job ${job.id}), and tell me the cause and how to fix it. Do not change files yet.` });
      talk();
    });
  });
}

async function showDiff(id, node) {
  const box = $('pre', node);
  const { text } = await api(`/api/desks/${id}/diff`, { path: node.dataset.path }).catch((problem) => ({ text: problemText(problem) }));
  // The name of the file is above it already.
  const lines = text.split('\n');
  const start = lines.findIndex((line) => line.startsWith('@@'));
  box.innerHTML = lines.slice(Math.max(0, start)).filter((line, at, all) => line || at < all.length - 1)
    .map((line) => `<i class="${{ '+': 'new', '-': 'old', '@': 'place' }[line[0]] ?? ''}">${escape(line) || ' '}</i>`).join('');
}
