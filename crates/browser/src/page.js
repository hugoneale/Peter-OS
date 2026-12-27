// Runs apart from the page's own scripts, which cannot see or change it.
(() => {
  const tell = (message) => window.webkit.messageHandlers.companion.postMessage(JSON.stringify({ tab: window.companionTab, ...message }));
  const seen = (box) => box.getClientRects().length > 0;
  const passwordBox = () => [...document.querySelectorAll('input[type=password]')].find(seen);
  const nameBox = (password) => {
    const all = [...(password.form || document).querySelectorAll('input')];
    const before = all.slice(0, all.indexOf(password)).filter((box) => seen(box) && ['text', 'email', 'tel', 'number'].includes(box.type));
    // A new account may have a telephone number or a second email box in between.
    return before.findLast((box) => box.type === 'email' || /username|email/.test(box.autocomplete)) || before.pop();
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
    lookForForm(again === true);
  };
  let waiting = 0;
  new MutationObserver(() => {
    clearTimeout(waiting);
    waiting = setTimeout(look, 300);
  }).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ['type', 'style', 'class', 'hidden'] });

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
    Object.getOwnPropertyDescriptor((box.tagName === 'TEXTAREA' ? HTMLTextAreaElement : HTMLInputElement).prototype, 'value').set.call(box, text);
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
    || tidy(box.placeholder) || tidy(box.title) || (['submit', 'button', 'reset'].includes(box.type) ? tidy(box.value) || 'Button' : box.type === 'file' ? 'Choose a file' : '');
  const kindOf = (box) => {
    const role = box.getAttribute('role');
    if (box.tagName === 'INPUT') {
      if (box.type === 'hidden') return null;
      if (['checkbox', 'radio'].includes(box.type)) return 'Tick';
      return ['submit', 'button', 'reset', 'image', 'file'].includes(box.type) ? 'Button' : box.type === 'password' ? 'Secret' : 'Box';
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
  let was = ['', null];
  document.addEventListener('mousedown', (e) => { const box = e.composedPath()[0]; was = [box.value ?? '', box]; }, true);
  const pressed = (box) => {
    if (box?.tagName !== 'INPUT' || !LINES.includes(box.type) || box.readOnly || box.disabled) return;
    const hints = `${box.autocomplete} ${box.name} ${box.id} ${box.inputMode}`.toLowerCase();
    if (/(^|\W|_)(cc-|card|cvv|cvc|security|sort|account|one-time|otp|pin|passcode|password|iban)/.test(hints)) return;
    const id = typing.push(box) - 1;
    const search = box.type === 'search' || box.getAttribute('role') === 'combobox' || box.enterKeyHint === 'search' || !!box.closest('[role=search]') || /search|(^|\W)q(\W|$)/.test(hints);
    const words = ['text', 'search'].includes(box.type) && !/user|login|email|code|number|numeric|decimal|phone|post|zip/.test(hints);
    tell({ typing: { id, label: nameOf(box), text: box.value, before: was[1] === box ? was[0] : box.value, search, words } });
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

  // ---- Forms for somebody's own details ----
  const SKIP = /search|card|\bcv[vc]\b|security|sort code|account n|\biban\b|one time|\botp\b|passcode|\bpin\b|captcha|coupon|promo|voucher|gift|recipient|friend|company|organisation|loyalty|quantity|maiden|middle|next of kin|user ?name|nick ?name|screen name|display name|file name/;
  const OFFICIAL = {
    'honorific-prefix': 'title', 'given-name': 'first', 'family-name': 'last', name: 'name', email: 'email', tel: 'phone', 'tel-national': 'phone',
    'street-address': 'address', 'address-line1': 'line1', 'address-line2': 'line2', 'address-level2': 'town', 'address-level1': 'county', 'postal-code': 'postcode',
    country: 'country', 'country-name': 'country', bday: 'birth', 'bday-day': 'day', 'bday-month': 'month', 'bday-year': 'year',
  };
  const WORDED = [
    ['email', /\be ?mail\b/], ['postcode', /post ?code|postal code|\bzip\b/], ['mobile', /\bmobile\b|\bcell\b/], ['landline', /land ?line|home (tele)?phone|home tel\b/],
    ['phone', /phone|\btel\b/], ['country', /\bcountry\b/], ['county', /\bcounty\b/], ['town', /\b(town|city)\b/],
    ['line1', /\baddress( line)? ?(1|one)\b|\bline ?1\b/], ['line2', /\baddress( line)? ?(2|two)\b|\bline ?2\b/], [null, /\baddress( line)? ?[3-9]\b|\bline ?[3-9]\b/],
    ['house', /\bhouse\b|building|\bflat\b/], ['street', /\bstreet\b|\broad\b/], ['line1', /\baddress\b/], ['title', /\btitle\b|salutation|honorific/],
    ['first', /\b(first|given) ?name\b|forename|\bf ?name\b/], ['last', /\b(last|family) ?name\b|surname|\bl ?name\b/], ['name', /\bname\b/],
  ];
  const spaced = (text) => (text || '').replace(/([a-z])([A-Z0-9])/g, '$1 $2').replace(/[^A-Za-z0-9]+/g, ' ').toLowerCase().trim();
  // Drawn where somebody can see it. A box hidden from the user is never filled in.
  const plain = (box) => {
    const at = box.getBoundingClientRect();
    if (at.width < 16 || at.height < 8 || at.right + scrollX <= 0 || at.bottom + scrollY <= 0) return false;
    for (let up = box; up; up = up.parentElement) {
      const look = getComputedStyle(up);
      if (+look.opacity < 0.2 || look.visibility === 'hidden' && up === box || /^inset\((50|100)%|^circle\(0/.test(look.clipPath)) return false;
    }
    return true;
  };
  const birthPart = (hint) => {
    const [d, m, y] = [/\b(day|dd)\b/, /\b(month|mm)\b/, /\b(year|yyyy|yy)\b/].map((word) => word.test(hint));
    return d + m + y !== 1 ? 'birth' : d ? 'day' : m ? 'month' : 'year';
  };
  const askOf = (box) => {
    if (box.disabled || box.readOnly || box.tagName === 'INPUT' && !['text', 'email', 'tel', 'number', 'date'].includes(box.type)) return null;
    const told = (box.getAttribute('autocomplete') || '').toLowerCase().split(/\s+/);
    if (told.some((word) => word.startsWith('cc-') || word === 'one-time-code')) return null;
    const official = told.map((word) => OFFICIAL[word]).find(Boolean);
    if (official && Object.hasOwn(OFFICIAL, told.at(-1))) return official;
    // Some labels go on to explain what happens to the answer.
    const hint = [box.name, box.id, nameOf(box).slice(0, 60), box.placeholder].map(spaced).join(' ');
    if (SKIP.test(hint)) return null;
    if (box.type === 'email') return 'email';
    if (/birth|\bdob\b/.test(hint)) return box.type === 'date' ? 'birth' : birthPart(hint);
    if (/\b(day|month|year|dd|mm|yyyy)\b/.test(hint)) {
      // Only when the boxes together are called a date of birth, and not when a card runs out.
      const around = box.closest('fieldset, [role=group]');
      return around && /birth/i.test(around.innerText) ? birthPart(hint) : null;
    }
    if (box.type === 'date') return null;
    const found = WORDED.find(([, words]) => words.test(hint));
    if (!found) return box.type === 'tel' ? 'phone' : null;
    return found[0] === 'line1' && box.tagName === 'TEXTAREA' ? 'address' : found[0];
  };
  const isNew = (box, asks, count) => {
    const told = box.autocomplete || '';
    if (told.includes('current-password')) return false;
    return told.includes('new-password') || count > 1 || asks > 2 || /\b(new|create|choose|confirm|repeat)\b/.test([box.name, box.id, nameOf(box), box.placeholder].map(spaced).join(' '));
  };
  let clicked = null;
  // The boxes of the form somebody would mean: the one they pressed, or the fullest.
  const details = () => {
    if (!window.isSecureContext) return null;
    const groups = new Map();
    const group = (box) => groups.get(box.form || document) || groups.set(box.form || document, { boxes: [], secrets: [] }).get(box.form || document);
    for (const box of document.querySelectorAll('input, select, textarea')) {
      if (box.type === 'password') {
        if (seen(box) && plain(box)) group(box).secrets.push(box);
        continue;
      }
      const ask = askOf(box);
      if (ask && plain(box)) group(box).boxes.push([box, ask]);
    }
    let best = null;
    for (const [form, { boxes, secrets }] of groups) {
      const count = new Set(boxes.map(([, ask]) => ask).filter((ask) => ask !== 'country')).size;
      const fresh = secrets.filter((box) => isNew(box, count, secrets.length));
      const chosen = clicked?.isConnected && (clicked.form || document) === form && boxes.some(([box]) => box === clicked);
      // One box for an email address is not worth a question until it is pressed.
      if (!count || !(count > 2 || fresh.length) && (!chosen || secrets.length)) continue;
      const score = count + fresh.length + (chosen ? 100 : 0);
      if (!best || score > best.score) best = { score, boxes, fresh };
    }
    return best;
  };
  const describe = () => {
    const form = details();
    if (!form) return null;
    const most = form.fresh.map((box) => box.maxLength).filter((most) => most > 0);
    return { asks: [...new Set(form.boxes.map(([, ask]) => ask))], password: form.fresh.length > 0, longest: most.length ? Math.min(...most) : 0 };
  };
  let formed = 'null';
  const lookForForm = (again) => {
    const form = describe();
    const now = JSON.stringify(form);
    if (now !== formed || (again && form)) tell({ form: form || false });
    formed = now;
  };
  document.addEventListener('click', (e) => {
    if (!e.isTrusted || !['INPUT', 'SELECT', 'TEXTAREA'].includes(e.target.tagName)) return;
    clicked = e.target;
    setTimeout(lookForForm, 60);
  }, true);

  const MONTHS = ['january', 'february', 'march', 'april', 'may', 'june', 'july', 'august', 'september', 'october', 'november', 'december'];
  const pick = (box, ask, text) => {
    if (box.selectedIndex > 0 && box.value) return false;
    const letters = (words) => words.toLowerCase().replace(/[^a-z0-9]/g, '');
    const wanted = {
      month: () => [MONTHS[text - 1], MONTHS[text - 1].slice(0, 3), text, text.padStart(2, '0')],
      day: () => [text, text.padStart(2, '0')],
      country: () => ['unitedkingdom', 'uk', 'gb', 'gbr', 'greatbritain'],
    }[ask]?.() || [letters(text)];
    const options = [...box.options].filter((option) => !option.disabled);
    // The words are tried first: a month may be numbered from nought behind them.
    const option = wanted.map((one) => options.find((option) => letters(option.text) === one)).find(Boolean) || wanted.map((one) => options.find((option) => letters(option.value) === one)).find(Boolean);
    if (!option) return false;
    Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(box, option.value);
    for (const kind of ['input', 'change']) box.dispatchEvent(new Event(kind, { bubbles: true }));
    return true;
  };
  window.companionFillForm = (host, answers, password) => {
    const form = location.host === host && window.isSecureContext && details();
    let boxes = 0, placed = false;
    for (const [box, ask] of form ? form.boxes : []) {
      let text = answers[ask];
      if (!text) continue;
      if (box.tagName === 'SELECT') {
        boxes += pick(box, ask, text);
        continue;
      }
      // What somebody has typed already is left alone.
      if (box.value) continue;
      if (ask === 'birth' && box.type !== 'date') {
        const [year, month, day] = text.split('-');
        text = `${day}/${month}/${year}`;
      }
      if (['day', 'month'].includes(ask)) text = text.padStart(2, '0');
      if (['phone', 'mobile', 'landline'].includes(ask)) text = text.replace(/[^+0-9]/g, '');
      if (box.maxLength > 0 && text.length > box.maxLength) continue;
      put(box, text);
      boxes += box.value !== '';
    }
    for (const box of password && form ? form.fresh : []) {
      put(box, password);
      placed ||= box.value === password;
    }
    tell({ filled: { boxes, password: placed } });
  };
  look();

  // ---- Colours for people who need them ----
  const RULES = {
    stronger: '*:not(img,video,canvas,svg,svg *,picture){color:#000!important;background-color:#fff!important;border-color:#000!important;text-shadow:none!important}a[href],a[href] *{color:#00309a!important;text-decoration:underline!important}',
    dark: 'html{background:#fff!important;filter:invert(1) hue-rotate(180deg)!important}img,video,canvas,picture,iframe,[style*="background-image"]{filter:invert(1) hue-rotate(180deg)!important}picture img{filter:none!important}',
  };
  let coloured;
  window.companionColours = (name) => {
    document.adoptedStyleSheets = [...document.adoptedStyleSheets].filter((sheet) => sheet !== coloured);
    coloured = null;
    if (!RULES[name]) return;
    // This also works on websites that forbid styles they did not make themselves.
    coloured = new CSSStyleSheet();
    coloured.replaceSync(RULES[name]);
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, coloured];
  };
})();
