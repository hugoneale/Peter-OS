// Answers the cookie questions that websites ask, the way the user has chosen.
// Runs in every frame, because many websites put the question in one of its own.
(() => {
  const top = window === window.top;
  const say = (cookies) => window.webkit.messageHandlers.companion.postMessage(JSON.stringify({ tab: window.companionTab, cookies }));
  // Buttons of the systems that most websites use: [no, yes].
  const KNOWN = [
    ['#onetrust-reject-all-handler, .ot-pc-refuse-all-handler', '#onetrust-accept-btn-handler, #accept-recommended-btn-handler'],
    ['#CybotCookiebotDialogBodyButtonDecline, #CybotCookiebotDialogBodyLevelButtonLevelOptinDeclineAll', '#CybotCookiebotDialogBodyLevelButtonLevelOptinAllowAll, #CybotCookiebotDialogBodyButtonAccept'],
    ['#W0wltc', '#L2AGLb'],
    ['#didomi-notice-disagree-button, .didomi-continue-without-agreeing', '#didomi-notice-agree-button'],
    ['.qc-cmp2-summary-buttons button[mode=secondary]:not([id*=more])', '.qc-cmp2-summary-buttons button[mode=primary]'],
    ['[data-testid=uc-deny-all-button]', '[data-testid=uc-accept-all-button]'],
    ['#truste-consent-required', '#truste-consent-button'],
    ['.cky-btn-reject', '.cky-btn-accept'],
    ['.cmplz-deny', '.cmplz-accept'],
    ['.osano-cm-denyAll', '.osano-cm-accept-all'],
    ['.fc-cta-do-not-consent', '.fc-cta-consent'],
    ['#ccc-notify-reject, #ccc-reject-settings', '#ccc-notify-accept, #ccc-recommended-settings'],
    ['#tarteaucitronAllDenied2', '#tarteaucitronPersonalize2'],
    ['#axeptio_btn_dismiss', '#axeptio_btn_acceptAll'],
    ['.iubenda-cs-reject-btn', '.iubenda-cs-accept-btn'],
    ['.cc-deny', '.cc-allow'],
    ['.js-reject-cookies, button[value=reject][name*=cookie], [data-reject-cookies]', '.js-accept-cookies, button[value=accept][name*=cookie], [data-accept-cookies]'],
    ['#nhsuk-cookie-banner__link_reject', '#nhsuk-cookie-banner__link_accept_analytics'],
  ];
  const NO = /^(reject|refuse|decline|deny|disagree|no,? thanks?|do not (accept|consent)|don.?t (accept|allow)|(use |allow |accept )?(only )?(strictly )?(necessary|essential|required)( cookies)?( only)?$|continue without|only (necessary|essential|required))/;
  const YES = /^(accept|allow|agree|i (accept|agree|understand)|ok(ay)?$|got it|yes|consent|that.?s (ok|fine)|continue$|understood)/;
  const MORE = /manage|settings|preferences|customi[sz]e|options|choose|more|learn|policy|view/;
  const COOKIES = /cookie|consent|privacy choices|similar technolog/i;

  const seen = (e) => {
    const area = e.getBoundingClientRect();
    if (area.width < 8 || area.height < 8) return false;
    const style = getComputedStyle(e);
    return style.visibility !== 'hidden' && style.display !== 'none' && +style.opacity > 0.05;
  };
  // Some of these questions are hidden from ordinary searches in a "shadow".
  const roots = () => {
    const all = [document];
    for (const e of document.querySelectorAll('*')) if (e.shadowRoot && all.length < 30) all.push(e.shadowRoot);
    return all;
  };
  const words = (e) => (e.innerText || e.value || e.getAttribute('aria-label') || '').trim().toLowerCase().replace(/\s+/g, ' ');
  const buttons = (within) => [...within.querySelectorAll('button, [role=button], input[type=submit], input[type=button], a')].filter((b) => words(b).length < 60 && words(b) && seen(b));

  const isQuestion = (box) => {
    const text = (box.innerText || '').slice(0, 6000);
    return text.length > 20 && COOKIES.test(text);
  };
  // The box that asks: named after cookies, a dialog, or fixed over the page.
  const boxes = (root) => {
    const named = [...root.querySelectorAll('[id*=cookie i], [class*=cookie i], [id*=consent i], [class*=consent i], [aria-label*=cookie i], [role=dialog], [role=alertdialog], dialog[open], [aria-modal=true]')];
    const over = [...root.querySelectorAll('body > *, body > * > *')].filter((e) => ['fixed', 'sticky'].includes(getComputedStyle(e).position));
    const whole = !top && document.body ? [document.body] : [];
    return [...named, ...over, ...whole].filter((e) => seen(e) && isQuestion(e) && !['HTML', 'MAIN', 'ARTICLE'].includes(e.tagName) && buttons(e).length > 0 && buttons(e).length < 25);
  };

  const find = () => {
    for (const root of roots()) {
      for (const [no, yes] of KNOWN) {
        const pick = (selector) => [...root.querySelectorAll(selector)].find(seen);
        const found = { no: pick(no), yes: pick(yes) };
        if (found.no || found.yes) return found;
      }
      for (const box of boxes(root)) {
        const all = buttons(box);
        const no = all.find((b) => NO.test(words(b)));
        const yes = all.find((b) => YES.test(words(b)) && !MORE.test(words(b)) && !NO.test(words(b)));
        if (no || yes) return { no, yes };
      }
    }
    return null;
  };

  let rule = top ? '' : 'wait', tries = 0, told = '', pressed = 0;
  // What a frame is asking, and how many frames there were at the time.
  let framed = '', frames = 0;
  const report = (state) => {
    // A frame says it again each time, in case nobody was listening yet.
    if (state === told && top) return;
    told = state;
    if (top) window.companionTab ? say(state) : (told = '');
    else window.top.postMessage({ companionCookies: 'found', state }, '*');
  };
  const look = () => {
    const found = find();
    if (!found) {
      if (window.frames.length < frames) framed = '';
      if (framed) return report(framed);
      if (told && told !== 'gone') report('gone');
      return;
    }
    if (!rule || rule === 'ask' || rule === 'wait') return report(found.no ? 'asking' : 'only-yes');
    const button = rule === 'yes' ? found.yes || found.no : found.no;
    // There is no way to say no here, so the user decides.
    if (!button) return report('only-yes');
    if (pressed > 4) return report('stuck');
    pressed++;
    button.click();
    setTimeout(look, 700);
  };
  const answer = window.companionAnswer = (chosen, everywhere) => {
    rule = chosen;
    pressed = 0;
    if (top && told && told !== 'gone' && chosen !== 'ask') report('gone');
    told = '';
    if (chosen !== 'ask') framed = '';
    look();
    if (top) for (let i = 0; i < window.frames.length; i++) window.frames[i].postMessage({ companionCookies: 'answer', rule: chosen }, '*');
  };
  addEventListener('message', (event) => {
    const kind = event.data && event.data.companionCookies;
    if (top && kind === 'found') {
      if (rule && rule !== 'ask' && event.data.state === 'asking') event.source?.postMessage({ companionCookies: 'answer', rule }, '*');
      if (event.data.state === 'gone') framed = '';
      else if (!rule || rule === 'ask' || event.data.state !== 'asking') framed = event.data.state;
      frames = window.frames.length;
      look();
    } else if (!top && kind === 'answer' && ['yes', 'no'].includes(event.data.rule)) {
      if (rule !== event.data.rule) answer(event.data.rule);
    }
  });
  // Questions often arrive late, but not for ever.
  const again = () => {
    look();
    if (++tries < 24 || (told && told !== 'gone')) setTimeout(again, tries < 10 ? 400 : 1500);
  };
  setTimeout(again, 200);
})();
