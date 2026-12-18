// How one notification reads, for the bell and for any other surface drawing
// core's feed. Core carries `title` and `body` on every notification and
// names nobody (`actor` is a user id): whatever wrote the notice wrote its
// words for this reader, so those words are the line, and only a
// notification that carries none is worded here from its kind.
// Whoever acted is named only when this instance can name them, and never as
// "Someone": a notice an external system sent is attributed to the account
// the instance records it under, not to a person who did anything, so a line
// that puts a name in front of it would name the wrong one.

const KIND_PREDICATE = {
  'document.comment.mentioned': 'mentioned you in a comment',
  'document.shared': 'shared a document with you',
};

// What the attention level asks of the reader, which is not who sent the
// notice: `agent` means no person has to act on it.
const ATTENTION = {
  human: { label: 'Needs you', hint: 'Waiting for you.' },
  agent: { label: 'Agent can handle it', hint: 'No person has to act on this one.' },
  silent: { label: '', hint: '' },
};

const text = (value) => (typeof value === 'string' ? value.trim() : '');

const capitalise = (value) => (value ? value[0].toUpperCase() + value.slice(1) : value);

const actorOf = (notification, nameOf) => {
  const name = text(nameOf?.(notification.actor));
  if (!name || name === notification.actor) return '';
  return notification.via_agent ? `${name}'s agent` : name;
};

const predicateOf = (notification) => {
  if (notification.kind === 'stream.published') return `posted in #${notification.stream}`;
  return KIND_PREDICATE[notification.kind] ?? '';
};

// A notification with no words of its own: said from its kind, with the actor
// when this instance can name them, and plainly from the kind itself when
// neither the vocabulary nor the directory can say more.
const sentenceOf = (notification, nameOf) => {
  const actor = actorOf(notification, nameOf);
  const predicate = predicateOf(notification);
  if (!predicate) return actor ? `${actor} raised ${notification.kind}` : notification.kind;
  return actor ? `${actor} ${predicate}` : capitalise(predicate);
};

export const noticeText = (notification, nameOf) => {
  const folded = notification.coalesce_count > 1 ? ` (${notification.coalesce_count})` : '';
  return `${text(notification.title) || sentenceOf(notification, nameOf)}${folded}`;
};

export const noticeBody = (notification) => text(notification.body);

// The link is the one the platform itself put on the notification; a subject
// this instance has no page for is shown without a link rather than sent to a
// route the client guessed.
export const noticeLink = (notification) => text(notification.action?.open_url);

export const noticeAttention = (notification) => ATTENTION[notification.attention] ?? ATTENTION.silent;

export const noticeActors = (notifications) => notifications
  .map((notification) => notification.actor)
  .filter(Boolean);
