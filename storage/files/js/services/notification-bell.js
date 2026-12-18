// The notification bell: the signed-in user's feed from core's notification
// fabric (mentions, shares, stream items and whatever a declared source put
// in their inbox), kept live from the AG-UI stream. Read state is stored per
// user in core, so this bell, the bridge and the documents MCP inbox show one
// unread count. What each line reads as is `notification-text.js`; the bell
// fetches, resolves the names it can, and draws.
import { rawFetch, rawResponse } from './api.js';
import { cloneRow, formatDate } from './drive-rows.js';
import { REOPENED, onDocumentEvent } from './doc-events.js';
import { initDelegation, onOutsideClick } from './events.js';
import {
  noticeActors,
  noticeAttention,
  noticeBody,
  noticeLink,
  noticeText,
} from './notification-text.js';

const LIST_LIMIT = 20;
const UNREAD_CAP = 1000;

const createBell = (root) => {
  const { inboxApi, peopleApi } = root.dataset;
  const names = new Map();
  const button = root.querySelector('[data-action="bell-toggle"]');
  const panel = root.querySelector('.sp-bell__panel');
  const list = root.querySelector('[data-slot="bell-list"]');
  const count = root.querySelector('[data-slot="bell-count"]');

  const setUnread = (unread, capped = unread >= UNREAD_CAP) => {
    const label = capped ? `${UNREAD_CAP}+` : String(unread);
    count.hidden = !unread;
    count.textContent = unread > 99 ? '99+' : label;
    button.setAttribute('aria-label', unread ? `Notifications, ${label} unread` : 'Notifications');
  };

  const markRead = (ids) => rawFetch(`${inboxApi}/read`, {
    method: 'POST',
    keepalive: true,
    body: JSON.stringify(ids ? { ids } : { all: true }),
  });

  // Names without the transport's error toast, for the same reason the feed
  // is read that way: the panel still opens when the people route cannot
  // answer, and an actor nobody can name is left out of the line. An id the
  // route does not name is remembered as nameless so it is asked for once.
  const resolveNames = async (notifications) => {
    const wanted = [...new Set(noticeActors(notifications))].filter((id) => !names.has(id));
    if (!peopleApi || !wanted.length) return;
    let answered = false;
    try {
      const resp = await rawResponse(`${peopleApi}?ids=${encodeURIComponent(wanted.join(','))}`);
      if (resp.ok) {
        for (const person of (await resp.json())?.people ?? []) {
          names.set(person.user_id, person.display_name || person.email || '');
        }
        answered = true;
      }
    } catch {
      // A name is a convenience, so a transport failure leaves the cache
      // alone and the next open asks again.
    }
    if (answered) for (const id of wanted) if (!names.has(id)) names.set(id, '');
  };

  const nameOf = (id) => names.get(id) ?? '';

  const item = (n) => {
    const attention = noticeAttention(n);
    const row = cloneRow('bell-item', {
      text: noticeText(n, nameOf),
      body: noticeBody(n),
      attention: attention.label,
      time: formatDate(n.last_event_at),
    });
    row.dataset.id = n.id;
    row.classList.toggle('sp-bell__item--unread', !n.read_at);
    row.classList.toggle('sp-bell__item--human', n.attention === 'human');
    const field = row.querySelector('[data-field="attention"]');
    if (attention.hint) field.title = attention.hint;
    const link = row.querySelector('[data-field="link"]');
    const url = noticeLink(n);
    if (url) link.href = url;
    link.addEventListener('click', () => {
      if (!n.read_at) markRead([n.id]).catch(() => undefined);
    });
    return row;
  };

  const showEmpty = () => {
    root.querySelector('[data-slot="bell-empty"]').hidden = list.children.length > 0;
  };

  // Read without the transport's error toast: a binary built without the
  // notifications feature answers 404 on every page, and the bell hides.
  const load = async () => {
    const resp = await rawResponse(`${inboxApi}?limit=${LIST_LIMIT}`);
    root.hidden = !resp.ok;
    if (!resp.ok) return;
    const body = await resp.json();
    const notifications = body?.notifications ?? [];
    await resolveNames(notifications);
    list.replaceChildren(...notifications.map(item));
    setUnread(body?.unread ?? 0, body?.unread_capped);
    showEmpty();
  };

  const readLocally = (ids) => {
    for (const row of list.children) {
      if (!ids.length || ids.includes(row.dataset.id)) row.classList.remove('sp-bell__item--unread');
    }
  };

  const created = async (value) => {
    await resolveNames([value.notification]);
    list.querySelector(`[data-id="${CSS.escape(value.notification.id)}"]`)?.remove();
    list.prepend(item(value.notification));
    if (list.children.length > LIST_LIMIT) list.lastElementChild.remove();
    setUnread(value.unread);
    showEmpty();
  };

  const onEvent = (name, value) => {
    if (name === 'notification.created') {
      created(value).catch(() => undefined);
    } else if (name === 'notification.read') {
      readLocally(value.ids);
      setUnread(value.unread);
    } else if (name === 'notification.escalated' || name === REOPENED) {
      load().catch(() => undefined);
    }
  };

  const toggle = (open) => {
    panel.hidden = !open;
    button.setAttribute('aria-expanded', String(open));
    if (!open) return;
    load().catch(() => undefined);
    panel.querySelector('a, button')?.focus();
  };

  button.addEventListener('click', () => toggle(panel.hidden));
  root.addEventListener('keydown', (evt) => {
    if (evt.key !== 'Escape' || panel.hidden) return;
    toggle(false);
    button.focus();
  });
  onOutsideClick((evt) => {
    if (!panel.hidden && !root.contains(evt.target)) toggle(false);
  });
  root.querySelector('[data-action="bell-read-all"]').addEventListener('click', async () => {
    const { unread } = await markRead(null);
    readLocally([]);
    setUnread(unread);
  });

  return { load, onEvent };
};

export const initNotificationBell = () => {
  const root = document.querySelector('[data-notification-bell]');
  if (!root) return;
  initDelegation();
  const bell = createBell(root);
  onDocumentEvent(bell.onEvent);
  bell.load().catch(() => undefined);
};
