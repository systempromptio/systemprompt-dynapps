// Part three of the page runtime (see runtime-core.js): every namespace
// `use()` hands out, the frozen `window.governance` with its alias
// `window.claude`, the page height the shell is told about, and the web
// links the person clicks, which the shell opens. A function expression the
// boot file calls with core's helpers and the mcp namespace.
(function governanceUse(core, mcp) {
  'use strict';
  const { ask, post, fail, later, served, framed, isPlainObject, CAPABILITIES } = core;
  const { callTool, watchTool, invalidate, listTools, serverHandle, describeTool } = mcp;

  const quiet = (method, params, fallback) => ask(method, params).catch(() => fallback);

  const BUILDERS = {
    permissions: () => ({
      state: (name) => ask('permissions.state', name === undefined ? {} : { name: String(name) }),
      request: (names) => ask('permissions.request', Array.isArray(names) ? { names: names.map(String) } : {}),
      manage: () => ask('permissions.manage', {}),
    }),
    mcp: () => ({ callTool, watchTool, invalidate, listTools, server: serverHandle, describeTool }),
    user: () => ({
      me: () => quiet('user.me', {}, { id: null, name: '', avatarUrl: '', color: '', email: null, isOwner: false, canEdit: false }),
      isOwner: () => quiet('user.me', {}, {}).then((me) => me.isOwner === true),
      canEdit: () => quiet('user.me', {}, {}).then((me) => me.canEdit === true),
      can: (capability) => quiet('user.can', { capability: String(capability) }, null),
      id: () => quiet('user.me', {}, {}).then((me) => me.id || null),
      name: () => quiet('user.me', {}, {}).then((me) => me.name || ''),
      avatarUrl: () => quiet('user.me', {}, {}).then((me) => (me.id ? me.avatarUrl : null)),
      email: () => quiet('user.me', {}, {}).then((me) => me.email || null),
      profiles: (ids, options) => {
        const list = [...new Set((typeof ids === 'string' ? [ids] : Array.from(ids || [])).map(String))];
        return quiet('user.profiles', { ids: list, roles: Boolean(options && options.roles) }, {});
      },
      search: (query) => quiet('user.search', { query: String(query) }, []),
    }),
    artifact: () => ({
      publish: (content) => {
        if (typeof content === 'string') return ask('artifact.publish', { html: content });
        if (isPlainObject(content)) return Promise.reject(fail('capability_disabled', 'the files form of publish is not available in this view'));
        return Promise.reject(fail('transform_error', 'publish takes the whole page as a string'));
      },
      edit: () => ask('artifact.edit', {}),
      sync: (fn) => Promise.resolve().then(() => (typeof fn === 'function' ? fn() : undefined)).then(() => {
        if (document.querySelector('artifact-sync, [artifact-sync]')) {
          throw fail('invalid_content', 'artifact sync saves nothing; publish the page instead');
        }
      }),
    }),
  };

  const namespaces = new Map();
  const namespace = (name) => {
    if (!namespaces.has(name)) namespaces.set(name, Object.freeze(BUILDERS[name]()));
    return namespaces.get(name);
  };

  const memo = new Map();
  const use = (name) => {
    const key = name === 'self' ? 'artifact' : name;
    if (!CAPABILITIES.includes(key)) return later(() => null);
    if (!memo.has(key)) {
      memo.set(key, served.then((names) => (names && names.includes(key) ? namespace(key) : null)));
    }
    return memo.get(key);
  };

  const api = Object.freeze({ use });
  Object.defineProperty(window, 'governance', { value: api, enumerable: true });
  Object.defineProperty(window, 'claude', { value: api, enumerable: true });

  if (framed && typeof ResizeObserver === 'function') {
    let last = 0;
    new ResizeObserver(() => {
      const height = document.documentElement.scrollHeight;
      if (height === last) return;
      last = height;
      post({ type: 'size', height });
    }).observe(document.documentElement);
  }

  // A web link the person clicks leaves the page only through the viewer:
  // the sandbox gives the frame no popups and no navigation of its own, so
  // the click asks the shell (`link.open`), which shows where it goes. A
  // link to a place in this same page, a click the page handled itself, a
  // synthetic click and any other scheme are left as they are.
  const sameDocument = (url) => {
    const here = window.location && window.location.href;
    return Boolean(here) && url.hash !== '' && url.href.split('#')[0] === String(here).split('#')[0];
  };
  // The line of the link the pointer clicked (a link can wrap), else its
  // first, in the frame's coordinates, so a viewer can stand its menu there.
  const lineOf = (anchor, event) => {
    const all = typeof anchor.getClientRects === 'function' ? Array.from(anchor.getClientRects()) : [];
    const rects = all.filter((box) => box.width > 0 || box.height > 0);
    const inside = (box) => event.clientX >= box.left && event.clientX <= box.left + box.width
      && event.clientY >= box.top && event.clientY <= box.top + box.height;
    const hit = rects.find(inside) || rects[0];
    return hit ? { left: hit.left, top: hit.top, width: hit.width, height: hit.height } : null;
  };
  const webLinkOf = (event) => {
    if (!event.isTrusted || event.defaultPrevented || event.button !== 0) return null;
    const target = event.target;
    const anchor = target && typeof target.closest === 'function' ? target.closest('a[href], area[href]') : null;
    if (!anchor || anchor.hasAttribute('download')) return null;
    let url;
    try {
      url = new URL(anchor.href);
    } catch {
      return null;
    }
    if ((url.protocol !== 'http:' && url.protocol !== 'https:') || sameDocument(url)) return null;
    const link = { url: url.href, shift: event.shiftKey === true };
    const rect = lineOf(anchor, event);
    return rect ? Object.assign(link, { rect }) : link;
  };
  if (framed) {
    window.addEventListener('click', (event) => {
      const link = webLinkOf(event);
      if (!link) return;
      event.preventDefault();
      ask('link.open', link).catch(() => null);
    });
  }
})
