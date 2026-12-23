// Runs apart from the page's own scripts, which cannot see or change it.
(() => {
  const tell = (message) => window.webkit.messageHandlers.companion.postMessage(JSON.stringify({ tab: window.companionTab, ...message }));
  const seen = (box) => box.getClientRects().length > 0;
  const passwordBox = () => [...document.querySelectorAll('input[type=password]')].find(seen);
  const nameBox = (password) => {
    const all = [...(password.form || document).querySelectorAll('input')];
    const before = all.slice(0, all.indexOf(password)).filter((box) => seen(box) && ['text', 'email', 'tel', 'number'].includes(box.type));
    return before.pop();
  };
  let there = false;
  const look = window.companionLook = () => {
    if (!window.companionTab) return;
    const now = !!passwordBox();
    if (now !== there) tell({ box: (there = now) });
  };
  let waiting = 0;
  new MutationObserver(() => {
    clearTimeout(waiting);
    waiting = setTimeout(look, 300);
  }).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ['type', 'style', 'class', 'hidden'] });
  look();

  let last = '';
  const sending = () => {
    const password = passwordBox();
    if (!password || !password.value) return;
    const name = nameBox(password);
    const message = { host: location.host, user: name ? name.value : '', password: password.value };
    if (JSON.stringify(message) === last) return;
    last = JSON.stringify(message);
    tell(message);
  };
  document.addEventListener('submit', sending, true);
  document.addEventListener('click', (e) => e.target.closest?.('button, input[type=submit], [role=button]') && sending(), true);
  document.addEventListener('keydown', (e) => e.key === 'Enter' && sending(), true);

  const put = (box, text) => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(box, text);
    for (const kind of ['input', 'change']) box.dispatchEvent(new Event(kind, { bubbles: true }));
  };
  window.companionFill = (host, user, password) => {
    const box = passwordBox();
    if (location.host !== host || !window.isSecureContext || !box) return;
    const name = nameBox(box);
    if (name && user) put(name, user);
    put(box, password);
    box.focus();
  };
})();
