// What one line of the notification bell reads as. The payloads here are the
// shapes core's feed really serves (`/api/v1/notifications` and the AG-UI
// `notification.created` event): `title`, `body`, `subjects`, `action` and an
// `actor` that is a user id, with no `actor_display` and no `excerpt` since
// core 0.88 removed them.
import test from 'node:test';
import assert from 'node:assert/strict';
import {
  noticeActors,
  noticeAttention,
  noticeBody,
  noticeLink,
  noticeText,
} from '../../storage/files/js/services/notification-text.js';

const NAMES = {
  '5178be87-341e-4617-89f3-93459608105b': 'Víctor Peris',
  'cb90d20d-2c95-4080-ae3d-0a8dc1065819': 'David Gómez Quilón',
};

const nameOf = (id) => NAMES[id] ?? '';
const nobody = () => '';

const notification = (fields) => ({
  id: 'n1',
  kind: 'document.shared',
  stream: null,
  actor: '5178be87-341e-4617-89f3-93459608105b',
  actor_is_agent: false,
  via_agent: null,
  subjects: [],
  attention: 'agent',
  attention_reason: 'default',
  action: { prompt: 'p', open_url: null, document_id: null, comment_id: null },
  title: '',
  body: '',
  coalesce_count: 1,
  ...fields,
});

// The two notices of the 2026-12-18 review, copied from what production
// serves: before the fix the bell drew "Someone farm.task.failed" and
// "Someone issue.reported" for them.
const farmFailed = notification({
  kind: 'farm.task.failed',
  actor: 'cb90d20d-2c95-4080-ae3d-0a8dc1065819',
  subjects: [{ kind: 'run', id: '01a288ee-ddfe-7fe6-bb05-03a8d72023bf' }],
  attention: 'human',
  attention_reason: 'sender',
  action: { prompt: 'p', open_url: null, document_id: null, comment_id: null },
  title: 'AT-000546 failed',
  body: 'timeout',
});

const issueReported = notification({
  kind: 'issue.reported',
  stream: 'issues',
  subjects: [{ kind: 'issue_report', id: 'b13039b3-303d-4629-bb5d-b852d57d1135' }],
  title: 'Feature plan: intake obligatorio antes de activar un plan',
});

test('a notice shows the title and body it was sent with', () => {
  assert.equal(noticeText(farmFailed, nameOf), 'AT-000546 failed');
  assert.equal(noticeBody(farmFailed), 'timeout');
});

test('a notice names no actor, not even one the directory can name', () => {
  assert.ok(!noticeText(farmFailed, nameOf).includes('David'));
  assert.ok(!noticeText(farmFailed, nameOf).includes('farm.task.failed'));
});

test('a reported issue shows its own title', () => {
  assert.equal(noticeText(issueReported, nameOf), 'Feature plan: intake obligatorio antes de activar un plan');
  assert.equal(noticeBody(issueReported), '');
});

test('nothing ever reads as Someone', () => {
  const lines = [farmFailed, issueReported, notification({}), notification({ kind: 'unknown.kind' })]
    .flatMap((n) => [noticeText(n, nameOf), noticeText(n, nobody)]);
  for (const line of lines) assert.ok(!line.includes('Someone'), line);
});

test('a notification with no words of its own is said from its kind and the actor', () => {
  assert.equal(noticeText(notification({}), nameOf), 'Víctor Peris shared a document with you');
  assert.equal(
    noticeText(notification({ kind: 'document.comment.mentioned' }), nameOf),
    'Víctor Peris mentioned you in a comment',
  );
  assert.equal(
    noticeText(notification({ kind: 'stream.published', stream: 'issues' }), nameOf),
    'Víctor Peris posted in #issues',
  );
});

test('an actor this instance cannot name is left out of the sentence', () => {
  assert.equal(noticeText(notification({}), nobody), 'Shared a document with you');
  assert.equal(
    noticeText(notification({ kind: 'document.comment.mentioned' }), nobody),
    'Mentioned you in a comment',
  );
  assert.equal(noticeText(notification({}), undefined), 'Shared a document with you');
});

test("an actor's agent is said as theirs", () => {
  assert.equal(
    noticeText(notification({ via_agent: 'drafter' }), nameOf),
    "Víctor Peris's agent shared a document with you",
  );
});

test('an unknown kind with no words falls back to the kind itself', () => {
  assert.equal(noticeText(notification({ kind: 'unknown.kind' }), nobody), 'unknown.kind');
  assert.equal(noticeText(notification({ kind: 'unknown.kind' }), nameOf), 'Víctor Peris raised unknown.kind');
});

test('a folded notification carries its count', () => {
  assert.equal(noticeText(notification({ title: 'Two things', coalesce_count: 2 }), nameOf), 'Two things (2)');
  assert.equal(noticeText(notification({ coalesce_count: 3 }), nameOf), 'Víctor Peris shared a document with you (3)');
});

test('the link is the one the platform put on the notification', () => {
  const shared = notification({
    action: { prompt: 'p', open_url: '/admin/drive/doc-1', document_id: 'doc-1', comment_id: null },
  });
  assert.equal(noticeLink(shared), '/admin/drive/doc-1');
  assert.equal(noticeLink(farmFailed), '');
  assert.equal(noticeLink(notification({ action: null })), '');
});

test('the attention label says who has to act, not who sent it', () => {
  assert.equal(noticeAttention(farmFailed).label, 'Needs you');
  assert.equal(noticeAttention(issueReported).label, 'Agent can handle it');
  assert.ok(!noticeAttention(issueReported).label.includes('your agent'));
  assert.equal(noticeAttention(notification({ attention: 'silent' })).label, '');
  assert.equal(noticeAttention(notification({ attention: 'what' })).label, '');
});

test('the actors of a page are asked for once each', () => {
  assert.deepEqual(
    noticeActors([farmFailed, issueReported, notification({ actor: null })]),
    ['cb90d20d-2c95-4080-ae3d-0a8dc1065819', '5178be87-341e-4617-89f3-93459608105b'],
  );
});
