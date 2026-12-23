// The script in each page of an agent. It adds nothing that you see. It shows the pictures of the project,
// and tells the window the height of the page, a link that you click and the answers of a form.
//
// The page runs in a closed frame. It can't read the office, and it has no internet. It starts before the
// scripts of the agent, and its names stay in this block, so they are free for the agent.

(() => {
  // The server puts the pictures here. The key is the address in the page.
  const PICTURES = {};
  const root = document.documentElement;
  const tell = (message) => parent.postMessage(message, '*');

  // A script can give an image its address, and the HTML can too.
  const source = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, 'src');
  Object.defineProperty(HTMLImageElement.prototype, 'src', { ...source, set(address) { source.set.call(this, PICTURES[address] ?? address); } });
  const SHOWS = [['img', 'src'], ['image', 'href'], ['image', 'xlink:href'], ['input[type=image]', 'src'], ['video', 'poster']];
  const showPictures = () => {
    for (const [name, attribute] of SHOWS) {
      for (const node of document.querySelectorAll(name)) {
        const picture = PICTURES[node.getAttribute(attribute)];
        if (picture) node.setAttribute(attribute, picture);
      }
    }
  };
  if (Object.keys(PICTURES).length) new MutationObserver(showPictures).observe(document, { subtree: true, childList: true, attributeFilter: ['src', 'href', 'poster'] });

  // A picture that does not load becomes its words.
  addEventListener('error', ({ target }) => {
    if (target.tagName === 'IMG' && !PICTURES[target.getAttribute('src')]) target.replaceWith(Object.assign(document.createElement('small'), { textContent: target.alt }));
  }, true);

  // The first fault in a script of the agent. Without this, you only see that nothing happens.
  let fault = '';
  const showFault = () => {
    if (!fault || document.readyState === 'loading') return;
    const line = document.createElement('p');
    line.style.cssText = 'margin: 10px 0 0; color: var(--bad-text, #bd3017); font-size: 13.5px;';
    line.textContent = `A part of this page does not work: ${fault}`;
    document.body.append(line);
  };
  addEventListener('error', ({ message }) => {
    if (!message || fault) return;
    fault = message;
    showFault();
  });

  // The height of the content. A page can be as high as its frame, or higher.
  const measure = () => tell({ page: 'height', height: Math.ceil(root.scrollHeight > root.clientHeight ? root.scrollHeight : root.getBoundingClientRect().height) });
  addEventListener('DOMContentLoaded', () => {
    showPictures();
    showFault();
    const sizes = new ResizeObserver(measure);
    sizes.observe(root);
    sizes.observe(document.body);
  });
  addEventListener('load', measure);

  addEventListener('click', (event) => {
    // The window knows if this text is a file.
    const code = event.target.closest?.('code');
    if (code && (event.ctrlKey || event.metaKey)) tell({ page: 'file', path: code.textContent.trim() });
    const link = event.target.closest?.('a[href]');
    if (!link || event.defaultPrevented) return;
    const to = link.getAttribute('href');
    event.preventDefault();
    if (to.startsWith('#')) document.getElementById(decodeURIComponent(to.slice(1)))?.scrollIntoView({ behavior: 'smooth' });
    else tell({ page: 'link', url: link.href });
  });

  // The answers of a form. The window puts them in your text box, and you send them.
  const clean = (text) => (text ?? '').replace(/\s+/g, ' ').replace(/[\s:*]+$/, '').trim();
  const nameOf = (field) => {
    const label = field.labels?.[0]?.cloneNode(true);
    label?.querySelectorAll('select, textarea, button, output, datalist').forEach((node) => node.remove());
    return clean(label?.textContent) || clean(field.ariaLabel) || clean(field.name || field.id || field.placeholder);
  };
  const groupOf = (field) => clean(field.closest('fieldset')?.querySelector('legend')?.textContent) || clean(field.name);
  function answersOf(form, button) {
    const answers = new Map();
    const add = (name, value) => { if (clean(value)) answers.set(name, [...answers.get(name) ?? [], value.trim()]); };
    const fields = [...form.elements];
    for (const field of fields) {
      if (field.disabled || !('value' in field) || ['OUTPUT', 'BUTTON'].includes(field.tagName)) continue;
      if (['submit', 'button', 'reset', 'image', 'password', 'hidden'].includes(field.type)) continue;
      const alone = field.type === 'checkbox' && fields.filter((one) => one.type === 'checkbox' && groupOf(one) === groupOf(field)).length < 2;
      if (alone) add(nameOf(field), field.checked ? 'yes' : 'no');
      else if (['checkbox', 'radio'].includes(field.type)) {
        if (field.checked) add(groupOf(field), nameOf(field) || field.value);
      } else if (field.tagName === 'SELECT') [...field.selectedOptions].forEach((option) => add(nameOf(field), option.textContent));
      else add(nameOf(field), field.type === 'file' ? [...field.files].map((file) => file.name).join(', ') : field.value);
    }
    // With more than one button, your choice is also an answer.
    const buttons = fields.filter((one) => one.type === 'submit');
    if (button && (buttons.length > 1 || !answers.size)) add('Choice', button.textContent || button.value);
    return [...answers].map(([name, values]) => (name ? `${name}: ${values.join(', ')}` : values.join(', '))).join('\n');
  }
  window.sendAnswer = (answer) => {
    const lines = answer && typeof answer === 'object' ? Object.entries(answer).map(([name, value]) => `${name}: ${typeof value === 'object' ? JSON.stringify(value) : value}`).join('\n') : String(answer ?? '');
    if (lines.trim()) tell({ page: 'answer', text: lines });
  };
  addEventListener('submit', (event) => {
    // A script of the page can use the form for something else.
    if (event.defaultPrevented) return;
    event.preventDefault();
    window.sendAnswer(answersOf(event.target, event.submitter));
  });
})();
