// The device link's two actions: submitting either code form swaps the panel to the
// waiting-on-the-bridge state while the request is in flight.
document.querySelectorAll('[data-device-form]').forEach((form) => {
  form.addEventListener('submit', () => {
    const actions = document.getElementById('device-actions');
    const waiting = document.getElementById('device-waiting');
    if (actions) actions.hidden = true;
    if (waiting) waiting.hidden = false;
  });
});
