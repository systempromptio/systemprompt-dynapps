// Password accounts: the page is server-rendered and its forms post
// themselves. This asks before a reset or a disable, which take effect at
// once, and copies a new password to the clipboard. The password is never
// stored, logged or sent anywhere by this script.
import { showToast } from '../services/toast.js';
import { showConfirmDialog } from '../services/confirm.js';
import { on, initDelegation } from '../services/events.js';

const CONFIRM = {
  reset: {
    title: (email) => `Reset the password of ${email}?`,
    message: 'The old password stops working and every session of this person is signed out. The new password is shown once.',
    label: 'Reset',
  },
  disable: {
    title: (email) => `Disable ${email}?`,
    message: 'The person is signed out everywhere at once and can no longer sign in.',
    label: 'Disable',
  },
};

const confirmSubmit = (event) => {
  const form = event.target.closest('form[data-confirm]');
  if (!form || form.dataset.confirmed === 'yes') return;
  const action = CONFIRM[form.dataset.confirm];
  if (!action) return;
  event.preventDefault();
  showConfirmDialog(action.title(form.dataset.email), action.message, action.label, () => {
    form.dataset.confirmed = 'yes';
    form.submit();
  });
};

const copyPassword = async () => {
  const text = document.querySelector('[data-field="issued-password"]')?.textContent ?? '';
  try {
    await navigator.clipboard.writeText(text);
    showToast('Password copied', 'success');
  } catch {
    showToast('Copy failed: select the password and copy it by hand', 'error');
  }
};

export const init = () => {
  initDelegation();
  document.addEventListener('submit', confirmSubmit);
  on('click', '[data-action="copy-password"]', copyPassword);
};

init();
