// The topbar's bottom line only once the panel has scrolled (G49): a flat line on a page that has
// not moved yet reads as a border the mockup never draws. The panel is the scroller on desktop but
// the document is the scroller on a phone (03-shell-layout.css), so both are watched.
export function initHeaderScroll() {
  const main = document.querySelector('.sp-shell__main');
  const topbar = document.querySelector('.sp-topbar');
  if (!main || !topbar) return;
  const update = () => {
    topbar.classList.toggle('is-scrolled', main.scrollTop > 0 || window.scrollY > 0);
  };
  main.addEventListener('scroll', update, { passive: true });
  window.addEventListener('scroll', update, { passive: true });
  update();
}
