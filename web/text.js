// Turns the Markdown of an agent into HTML. All text is escaped first, so an agent can't put its
// own HTML or scripts in the page.

const ESCAPES = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };

export const escape = (text) => String(text ?? '').replace(/[&<>"']/g, (c) => ESCAPES[c]);

function inline(text) {
  const kept = [];
  const keep = (html) => `\u0000${kept.push(html) - 1}\u0000`;
  let html = escape(text.replaceAll('\u0000', ''));
  html = html.replace(/(`+)(.+?)\1/g, (_, ticks, code) => keep(`<code>${code.trim()}</code>`));
  html = html.replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, (_, label, url) =>
    keep(`<a href="${url}" target="_blank" rel="noreferrer noopener">${label}</a>`));
  // A link to a file on this computer. places.js finds out if the file is there.
  html = html.replace(/\[([^\]]+)\]\((?:&lt;)?((?:file:\/{2,3})?(?:[a-zA-Z]:[\\/])?[^():#]+(?::\d+){0,2}(?:#L[\dL-]+)?)(?:&gt;)?\)/g, (_, label, path) =>
    keep(`<a data-file="${path}">${label}</a>`));
  html = html.replace(/https?:\/\/[^\s<\u0000]+[^\s<\u0000.,:;!?)]/g, (url) =>
    keep(`<a href="${url}" target="_blank" rel="noreferrer noopener">${url}</a>`));
  html = html.replace(/\bfile:\/{2,3}[^\s<\u0000]+[^\s<\u0000.,:;!?)]/g, (path) => keep(`<span data-file="${path}">${path}</span>`));
  html = html.replace(/(?<![\w\\/.:-])(?:[a-zA-Z]:[\\/]|~[\\/]|\.{0,2}[\\/])?(?:[\w.@+-]+[\\/])+[\w.@+-]*\w(?::\d+){0,2}/g, (path) =>
    keep(`<span data-file="${path}">${path}</span>`));
  html = html
    .replace(/\*\*(?=\S)(.+?)(?<=\S)\*\*/g, '<strong>$1</strong>')
    .replace(/(^|[^\w*])\*(?=[^\s*])(.+?)(?<=[^\s*])\*(?![\w*])/g, '$1<em>$2</em>')
    .replace(/~~(.+?)~~/g, '<del>$1</del>');
  // A link label can have code in it, so put the kept parts back from the outside in.
  while (html.includes('\u0000')) html = html.replace(/\u0000(\d+)\u0000/g, (_, n) => kept[n]);
  return html;
}

const LIST = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/;
const cells = (line) => line.trim().replace(/^\||\|$/g, '').split(/(?<!\\)\|/).map((c) => c.trim());

function list(lines) {
  const first = lines[0].match(LIST);
  const depth = first[1].length;
  const ordered = /\d/.test(first[2]);
  const entries = [];
  for (const line of lines) {
    const match = line.match(LIST);
    if (match && match[1].length <= depth) entries.push({ text: match[3], inner: [] });
    else entries.at(-1).inner.push(line);
  }
  const html = entries.map(({ text, inner }) => {
    const box = text.match(/^\[([ xX])\]\s+(.*)$/);
    const label = box ? `${box[1] === ' ' ? '\u2610' : '\u2611'} ${inline(box[2])}` : inline(text);
    const at = inner.findIndex((l) => LIST.test(l));
    const loose = (at < 0 ? inner : inner.slice(0, at)).map((l) => ` ${inline(l.trim())}`).join('');
    return `<li>${label}${loose}${at < 0 ? '' : list(inner.slice(at))}</li>`;
  });
  const start = ordered ? parseInt(first[2], 10) : 1;
  return ordered ? `<ol start="${start}">${html.join('')}</ol>` : `<ul>${html.join('')}</ul>`;
}

export function markdown(source) {
  const lines = String(source ?? '').replace(/\r\n?/g, '\n').split('\n');
  const out = [];
  let i = 0;
  const take = (test) => {
    const part = [];
    while (i < lines.length && test(lines[i])) part.push(lines[i++]);
    return part;
  };
  while (i < lines.length) {
    const line = lines[i];
    const fence = line.match(/^\s*(`{3,}|~{3,})\s*([\w+#.-]*)/);
    if (!line.trim()) {
      i += 1;
    } else if (fence) {
      i += 1;
      const code = take((l) => !l.trim().startsWith(fence[1]));
      i += 1;
      out.push(`<pre data-kind="${escape(fence[2])}"><code>${escape(code.join('\n'))}</code></pre>`);
    } else if (/^#{1,6}\s/.test(line)) {
      const [, marks, text] = line.match(/^(#+)\s+(.*?)\s*#*$/) ?? [null, '#', line];
      const level = Math.min(marks.length + 2, 6);
      out.push(`<h${level}>${inline(text)}</h${level}>`);
      i += 1;
    } else if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
      out.push('<hr>');
      i += 1;
    } else if (/^\s*>/.test(line)) {
      const quote = take((l) => /^\s*>/.test(l)).map((l) => l.replace(/^\s*>\s?/, ''));
      out.push(`<blockquote>${markdown(quote.join('\n'))}</blockquote>`);
    } else if (LIST.test(line)) {
      out.push(list(take((l) => l.trim() && (LIST.test(l) || /^\s+\S/.test(l)))));
    } else if (line.includes('|') && /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(lines[i + 1] ?? '')) {
      const head = cells(line);
      i += 2;
      const rows = take((l) => l.includes('|') && l.trim()).map(cells);
      const row = (tag, r) => `<tr>${head.map((_, n) => `<${tag}>${inline(r[n] ?? '')}</${tag}>`).join('')}</tr>`;
      out.push(`<div class="table"><table><thead>${row('th', head)}</thead><tbody>${rows.map((r) => row('td', r)).join('')}</tbody></table></div>`);
    } else {
      const text = [lines[i++]];
      text.push(...take((l) => l.trim() && !LIST.test(l) && !/^\s*(`{3}|~{3}|#{1,6}\s|>)/.test(l)));
      out.push(`<p>${text.map(inline).join('<br>')}</p>`);
    }
  }
  return out.join('');
}
