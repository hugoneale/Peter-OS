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
  // ---- Is the page asking whether somebody is a robot? ----
  const CHECKS = /^https:\/\/(www\.google\.com\/recaptcha\/|www\.recaptcha\.net\/|challenges\.cloudflare\.com\/|([\w-]+\.)*(hcaptcha|captcha-delivery|arkoselabs|funcaptcha|px-captcha|geetest)\.com\/|([\w-]+\.)*(px-cloud|perimeterx)\.net\/)/;
  const ROBOT = /are you (a )?(human|robot|real person)|not a (ro)?bot\b|(verify|confirm|check(ing)?|make sure|prove)( that)? you( are|.re) (a )?(human|real person|not a)|unusual traffic|press (and|&) hold/i;
  const large = (box) => {
    const area = box.getBoundingClientRect();
    return area.width >= 120 && area.height >= 50 && getComputedStyle(box).visibility !== 'hidden';
  };
  const robotCheck = () => {
    // Many pages have a small sign of a check that never asks anything.
    const inside = [...document.querySelectorAll('iframe[src], .cf-turnstile, .h-captcha, .g-recaptcha, #px-captcha')]
      .some((box) => (box.tagName !== 'IFRAME' || CHECKS.test(box.src)) && !box.closest('.grecaptcha-badge') && box.dataset.size !== 'invisible' && large(box));
    if (inside) return 'inside';
    // A page with little else on it, and not a story about robots.
    const body = document.body;
    if (!body || document.getElementsByTagName('*').length > 500) return '';
    const text = `${document.title} ${body.innerText}`;
    return text.length < 1500 && ROBOT.test(text) ? 'own' : '';
  };
  let there = false, asked = '';
  const look = window.companionLook = (again) => {
    if (!window.companionTab) return;
    const now = !!passwordBox();
    // A page that is gone back to remembers what it said, but nobody else does.
    if (now !== there || (again === true && now)) tell({ box: (there = now) });
    const check = robotCheck();
    if (check !== asked || (again === true && check)) tell({ robot: (asked = check) });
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
  document.addEventListener('keydown', (e) => e.key === 'Enter' && e.target.matches?.('input') && sending(), true);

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

  // ---- What is on the page, for screen readers and for reading aloud ----
  const BLOCKS = 'p,div,ul,ol,dl,table,section,article,main,header,footer,nav,aside,form,h1,h2,h3,h4,h5,h6,blockquote,pre,figure,fieldset';
  const tidy = (text) => (text || '').replace(/\s+/g, ' ').trim().slice(0, 1500);
  const byId = (box, name) => tidy((box.getAttribute(name) || '').split(/\s+/).map((id) => id && document.getElementById(id)?.innerText).filter(Boolean).join(' '));
  const nameOf = (box) => byId(box, 'aria-labelledby') || tidy(box.getAttribute('aria-label')) || tidy(box.labels?.[0]?.innerText)
    || (['INPUT', 'SELECT', 'TEXTAREA'].includes(box.tagName) ? '' : tidy(box.innerText)) || tidy(box.querySelector('img[alt]')?.alt)
    || tidy(box.placeholder) || tidy(box.title) || (['submit', 'button', 'reset'].includes(box.type) ? tidy(box.value) || 'Button' : '');
  const kindOf = (box) => {
    const role = box.getAttribute('role');
    if (box.tagName === 'INPUT') {
      if (box.type === 'hidden') return null;
      if (['checkbox', 'radio'].includes(box.type)) return 'Tick';
      return ['submit', 'button', 'reset', 'image'].includes(box.type) ? 'Button' : box.type === 'password' ? 'Secret' : 'Box';
    }
    if (box.tagName === 'TEXTAREA' || box.isContentEditable && !box.parentElement?.isContentEditable) return 'Box';
    if (box.tagName === 'SELECT') return 'List';
    if (['checkbox', 'radio', 'switch'].includes(role)) return 'Tick';
    if (['BUTTON', 'SUMMARY'].includes(box.tagName) || ['button', 'tab', 'menuitem', 'option'].includes(role)) return 'Button';
    if (box.tagName === 'A' && box.href || role === 'link') return 'Link';
    return null;
  };
  let boxes = [];
  const place = (box) => {
    const at = box.getBoundingClientRect();
    return [at.left / innerWidth, at.top / innerHeight, at.right / innerWidth, at.bottom / innerHeight].map((n) => Math.round(n * 1e4) / 1e4);
  };
  const parts = () => {
    const found = [];
    boxes = [];
    const add = (box, kind, text, inside, value = '') => {
      if (!text && !['Box', 'Secret', 'List', 'Tick'].includes(kind)) return;
      found.push({ id: boxes.length, kind, text, value, inside, at: place(box) });
      boxes.push(box);
    };
    const walk = (box, inside) => {
      if (found.length >= 1200 || ['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'svg', 'IFRAME'].includes(box.tagName) || box.getAttribute('aria-hidden') === 'true') return;
      const look = getComputedStyle(box);
      if (look.display === 'none' || look.visibility === 'hidden') return;
      const kind = kindOf(box);
      if (kind) {
        const value = kind === 'Tick' ? (box.checked || box.getAttribute('aria-checked') === 'true' ? 'on' : 'off')
          : kind === 'List' ? tidy(box.selectedOptions?.[0]?.text) : kind === 'Box' ? tidy(box.value ?? box.innerText) : '';
        return add(box, kind, nameOf(box), inside, value);
      }
      if (box.tagName === 'IMG') return add(box, 'Picture', tidy(box.alt), inside);
      // Read out with the box it belongs to.
      if (box.tagName === 'LABEL' && box.control) {
        for (const child of box.children) walk(child, false);
        return;
      }
      const level = /^H[1-6]$/.test(box.tagName) ? +box.tagName[1] : box.getAttribute('role') === 'heading' ? +box.getAttribute('aria-level') || 2 : 0;
      const own = [...box.childNodes].filter((node) => node.nodeType === 3 && node.data.trim());
      if (!inside && (level || own.length)) {
        if (level) {
          add(box, { Heading: Math.min(level, 6) }, tidy(box.innerText), false);
          inside = true;
        } else if (!box.querySelector(BLOCKS)) {
          add(box, 'Words', tidy(box.innerText), false);
          inside = true;
        } else {
          // Writing with other blocks in the middle of it.
          for (const node of box.childNodes) {
            if (node.nodeType === 3 && node.data.trim()) add(box, 'Words', tidy(node.data), false);
            else if (node.nodeType === 1) walk(node, false);
          }
          return;
        }
      }
      for (const child of (box.shadowRoot || box).children) walk(child, inside);
    };
    if (document.body) walk(document.body, false);
    return found;
  };
  let watching = false, later = 0, before = '';
  const report = () => {
    if (!watching || !window.companionTab) return;
    const now = parts();
    const words = JSON.stringify(now);
    if (words === before) return;
    before = words;
    tell({ parts: now });
  };
  const soon = () => {
    if (!watching || later) return;
    later = setTimeout(() => { later = 0; report(); }, 150);
  };
  new MutationObserver(soon).observe(document, { childList: true, subtree: true, characterData: true, attributes: true });
  for (const kind of ['scroll', 'input', 'change', 'resize', 'load']) addEventListener(kind, soon, { capture: true, passive: true });
  window.companionWatch = (on) => {
    watching = on;
    before = '';
    report();
  };
  window.companionReach = (id) => {
    boxes[id]?.scrollIntoView({ block: 'center' });
    soon();
  };
  window.companionUse = (id) => {
    const box = boxes[id];
    if (!box?.isConnected) return '';
    box.scrollIntoView({ block: 'center' });
    box.focus({ preventScroll: true });
    const kind = kindOf(box);
    if (kind === 'Box' || kind === 'Secret') return '';
    if (document.activeElement !== box) {
      box.click();
      return '';
    }
    return kind === 'Tick' || kind === 'List' ? 'tick' : 'press';
  };

  // ---- The box being typed in, which is also shown large ----
  let typing = [];
  const LINES = ['text', 'search', 'email', 'url', 'tel'];
  const pressed = (box) => {
    if (box?.tagName !== 'INPUT' || !LINES.includes(box.type) || box.readOnly || box.disabled) return;
    const hints = `${box.autocomplete} ${box.name} ${box.id} ${box.inputMode}`.toLowerCase();
    if (/(^|\W|_)(cc-|card|cvv|cvc|security|sort|account|one-time|otp|pin|passcode|password|iban)/.test(hints)) return;
    const id = typing.push(box) - 1;
    const search = box.type === 'search' || box.getAttribute('role') === 'combobox' || box.enterKeyHint === 'search' || !!box.closest('[role=search]') || /search|(^|\W)q(\W|$)/.test(hints);
    const words = ['text', 'search'].includes(box.type) && !/user|login|email|code|number|numeric|decimal|phone|post|zip/.test(hints);
    tell({ typing: { id, label: nameOf(box), text: box.value, search, words } });
  };
  // Just after the page has done whatever it does when the box is pressed.
  document.addEventListener('click', (e) => e.isTrusted && setTimeout(() => pressed(document.activeElement?.shadowRoot?.activeElement || document.activeElement), 60), true);
  window.companionPut = (id, text, enter) => {
    const box = typing[id];
    if (!box?.isConnected) return '';
    if (box.value !== text) put(box, text);
    if (enter) box.focus();
    return enter ? 'press' : '';
  };

  // ---- Colours for people who need them ----
  const RULES = {
    stronger: '*:not(img,video,canvas,svg,svg *,picture){color:#000!important;background-color:#fff!important;border-color:#000!important;text-shadow:none!important}a[href],a[href] *{color:#00309a!important;text-decoration:underline!important}',
    dark: 'html{background:#fff!important;filter:invert(1) hue-rotate(180deg)!important}img,video,canvas,picture,iframe,[style*="background-image"]{filter:invert(1) hue-rotate(180deg)!important}picture img{filter:none!important}',
  };
  let coloured;
  window.companionColours = (name) => {
    coloured?.remove();
    coloured = null;
    if (!RULES[name]) return;
    coloured = document.createElement('style');
    coloured.textContent = RULES[name];
    (document.head || document.documentElement).append(coloured);
  };
})();
