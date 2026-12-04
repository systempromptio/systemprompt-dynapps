// The viewer's own prompts in the shell of a live page: allowing a
// connector for the page, approving one action, opening a link the page
// asks to open, and the permissions panel.
// They are the shell's, drawn outside the page's frame, so the page can
// neither draw nor click them. One dialog is open at a time; a second ask
// waits for the first to close. A server is shown by its name (`nameOf`, the
// broker's display name, else its id). All text is set with textContent.
const STATES = [
  ['granted', 'Allowed'],
  ['prompt', 'Ask first'],
  ['denied', 'Blocked'],
];

const el = (tag, className, attrs = {}) => Object.assign(document.createElement(tag), { className, ...attrs });

export const createPrompts = (root, onOpenChange, nameOf = (server) => server) => {
  let queue = Promise.resolve();
  let open = false;

  const dialog = (build) => {
    const run = () => new Promise((resolve) => {
      const shell = el('dialog', 'sp-dialog sp-live-page__dialog');
      const form = el('form', 'sp-dialog-form', { method: 'dialog' });
      const finish = build(form, resolve, shell);
      shell.append(form);
      shell.addEventListener('close', () => {
        shell.remove();
        open = false;
        onOpenChange(false);
        finish(shell.returnValue);
      }, { once: true });
      root.append(shell);
      open = true;
      onOpenChange(true);
      shell.showModal();
    });
    const next = queue.then(run, run);
    queue = next.then(() => null, () => null);
    return next;
  };

  const actions = (form, cancel, accept) => {
    const menu = el('menu', 'sp-live-page__actions');
    menu.append(
      el('button', 'sp-btn sp-btn--sm sp-btn--ghost', { type: 'submit', value: 'cancel', textContent: cancel }),
      el('button', 'sp-btn sp-btn--sm sp-btn--primary', { type: 'submit', value: 'accept', textContent: accept }),
    );
    form.append(menu);
  };

  const facts = (form, summary) => {
    if (summary.length === 0) return;
    const list = el('dl', 'sp-live-page__summary');
    summary.forEach(([key, text]) => list.append(el('dt', '', { textContent: key }), el('dd', '', { textContent: text })));
    form.append(list);
  };

  // With `call` (a page's own call waiting on it), the one Allow both opens
  // the connector to the page and approves that call, so it names the call.
  const consent = (servers, call) => dialog((form, resolve) => {
    form.append(
      el('h3', '', { textContent: 'Allow this page to use your connectors?' }),
      el('p', 'sp-live-page__text', { textContent: 'It reads and acts as you, with your own access, through:' }),
    );
    const list = el('ul', 'sp-live-page__servers');
    list.append(...servers.map((server) => el('li', '', { textContent: nameOf(server) })));
    form.append(list);
    if (call) {
      form.append(el('p', 'sp-live-page__text', { textContent: `Allow also runs "${call.tool}" on "${nameOf(call.server)}" now, as you. It may change data there.` }));
      facts(form, call.summary);
    }
    form.append(el('p', 'sp-live-page__muted', { textContent: 'You can change this later in the page\'s permissions.' }));
    actions(form, 'Don\'t allow', 'Allow');
    return (value) => resolve(value === 'accept');
  });

  const confirm = ({ server, tool, summary }) => dialog((form, resolve) => {
    form.append(
      el('h3', '', { textContent: 'Allow this action?' }),
      el('p', 'sp-live-page__text', { textContent: `The page wants to run "${tool}" on "${nameOf(server)}" as you. It may change data there.` }),
    );
    facts(form, summary);
    actions(form, 'Cancel', 'Allow');
    return (value) => resolve(value === 'accept');
  });

  // The whole address is shown, so the viewer sees where a link goes before
  // leaving. Open is the shell's own link, followed by the viewer's click in
  // a new tab with no opener and no referrer; the page never opens it.
  const link = (url) => dialog((form, resolve, shell) => {
    let opened = false;
    form.append(
      el('h3', '', { textContent: 'Open this link?' }),
      el('p', 'sp-live-page__text', { textContent: 'The page links to:' }),
      el('p', 'sp-live-page__url', { textContent: url }),
      el('p', 'sp-live-page__muted', { textContent: 'It opens in a new tab, outside this page.' }),
    );
    const copy = el('button', 'sp-btn sp-btn--sm sp-btn--ghost', { type: 'button', textContent: 'Copy link' });
    copy.addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(url);
        copy.textContent = 'Copied';
      } catch {
        copy.textContent = 'Copy failed';
      }
    });
    const follow = el('a', 'sp-btn sp-btn--sm sp-btn--primary', { href: url, target: '_blank', rel: 'noopener noreferrer', textContent: 'Open link' });
    follow.addEventListener('click', () => {
      opened = true;
      setTimeout(() => shell.close('open'), 0);
    });
    const menu = el('menu', 'sp-live-page__actions');
    menu.append(
      el('button', 'sp-btn sp-btn--sm sp-btn--ghost', { type: 'submit', value: 'cancel', textContent: 'Cancel' }),
      copy,
      follow,
    );
    form.append(menu);
    return () => resolve(opened);
  });

  const panel = ({ servers, states, decide }) => dialog((form, resolve) => {
    form.append(el('h3', '', { textContent: 'Page permissions' }));
    if (servers.length === 0) form.append(el('p', 'sp-live-page__muted', { textContent: 'This page uses no connectors.' }));
    const rows = el('ul', 'sp-live-page__permissions');
    servers.forEach((server) => {
      const scope = `mcp:${server}`;
      const choice = el('select', 'sp-live-page__choice', { name: scope });
      choice.setAttribute('aria-label', `Access to ${nameOf(server)}`);
      STATES.forEach(([value, label]) => choice.append(el('option', '', { value, textContent: label, selected: states[scope] === value })));
      choice.addEventListener('change', async () => {
        choice.disabled = true;
        try {
          await decide(scope, choice.value);
        } finally {
          choice.disabled = false;
        }
      });
      const row = el('li', 'sp-live-page__permission');
      row.append(el('span', '', { textContent: nameOf(server) }), choice);
      rows.append(row);
    });
    form.append(rows);
    const menu = el('menu', 'sp-live-page__actions');
    menu.append(el('button', 'sp-btn sp-btn--sm sp-btn--primary', { type: 'submit', value: 'close', textContent: 'Done' }));
    form.append(menu);
    return () => resolve();
  });

  return { consent, confirm, link, panel, busy: () => open };
};
