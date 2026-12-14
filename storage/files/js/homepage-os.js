// G87: the visitor's own system becomes the main button and the highlighted card; the other two
// stay one click away under «Also for».
const ua = navigator.userAgent || '';
const os = /Win/.test(ua) ? 'win' : /Linux|X11/.test(ua) && !/Android/.test(ua) ? 'linux' : 'mac';
const mine = document.querySelector(`.home-os[data-os="${os}"]`);
const main = document.querySelector('[data-home-main]');
if (mine && main) {
  main.href = mine.href;
  main.setAttribute('data-os', os);
  const name = main.querySelector('[data-home-main-name]');
  if (name) name.textContent = mine.getAttribute('data-name');
  mine.classList.add('is-current');
}
const card = document.querySelector(`.home-dl[data-os="${os}"]`);
if (card) card.classList.add('is-current');
