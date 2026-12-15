const SSO_MESSAGES = {
  unavailable: 'Single sign-on is not configured on this instance yet. Contact the platform team.',
  no_subject: 'Dynapps SSO (Microsoft Entra ID) did not identify your account (no NameID in the assertion). IT needs to add a Name ID claim to the Entra ID enterprise application.',
  invalid_assertion: 'Dynapps SSO (Microsoft Entra ID) refused or cancelled the sign-in, or returned a response this platform could not verify. Try again; if it persists, contact the platform team.',
  no_email: 'Dynapps SSO (Microsoft Entra ID) did not return an email address for your account. Contact the platform team.',
  forbidden: 'Your account is not on an email domain this platform accepts.',
  no_group: 'Your account is not in a Systemprompt-* Entra ID group, so it has no access here. Ask IT to add you to the right group.',
  not_provisioned: 'No account exists for you yet. Ask IT to add you to a Systemprompt-* Entra ID group.',
  group_overage: 'Your account is in too many Entra ID groups for the sign-in to list them. Ask IT to emit only the groups assigned to the application.',
  correlation_lost: 'Dynapps SSO (Microsoft Entra ID) sent a sign-in this platform did not start. Start again from this page.',
  email_in_use: 'An existing account already uses your email address, and this platform does not link it to your Dynapps SSO (Microsoft Entra ID) identity automatically. Contact the platform team to have the accounts linked.',
  link_ineligible: 'Your email address belongs to an existing account that cannot be linked to single sign-on. Contact the platform team.',
  account_unavailable: 'Your account is disabled or no longer available on this platform. Contact the platform team.',
  error: 'Sign-in failed or the sign-in page expired. Start again from this page.'
};

// `invalid` covers a wrong password, an unknown email and a locked account
// alike, so the page never says whether an account exists.
const PASSWORD_MESSAGES = {
  invalid: 'The email or password is not correct, or the account is temporarily locked after too many attempts. Try again later, or ask your administrator to reset your password.',
  expired: 'Your account has expired. Ask your administrator to extend it.',
  disabled: 'Your account is disabled. Ask your administrator.',
  error: 'Sign-in failed. Try again; if it persists, contact your administrator.'
};

const DEV_MESSAGES = {
  invalid: 'This developer login link is invalid, expired or already used. Run just dev-login again for a new one.'
};

const params = new URLSearchParams(window.location.search);

function showError(message, withRetry) {
  const errEl = document.getElementById('error');
  if (errEl) {
    errEl.textContent = message;
    errEl.hidden = false;
  }
  const retryEl = document.getElementById('retry');
  if (retryEl && withRetry) {
    retryEl.hidden = false;
  }
}

const ssoStatus = params.get('sso');
const passwordStatus = params.get('password');
const devStatus = params.get('dev');
if (ssoStatus) {
  showError(SSO_MESSAGES[ssoStatus] || SSO_MESSAGES.error, true);
} else if (passwordStatus) {
  showError(PASSWORD_MESSAGES[passwordStatus] || PASSWORD_MESSAGES.error, false);
} else if (devStatus) {
  showError(DEV_MESSAGES[devStatus] || DEV_MESSAGES.invalid, false);
}
