// Runs in the page's own space, before anything else, in the parts of a page that
// belong to another website. They can't keep cookies in SafeSerf. This holds on a
// website where a robot check is allowed to as well, when WebKit lets them all.
(() => {
  if (window === window.top || window.origin === 'null') return;
  const site = (address) => {
    const names = new URL(address).hostname.split('.');
    const two = names.length > 2 && names.at(-1).length === 2 && names.at(-2).length <= 3;
    return names.slice(two ? -3 : -2).join('.');
  };
  const above = location.ancestorOrigins;
  const whole = above?.[above.length - 1];
  if (!whole || whole === 'null' || site(whole) === site(window.origin)) return;
  if (/^https:\/\/(www\.google\.com|www\.recaptcha\.net|challenges\.cloudflare\.com|([\w-]+\.)*(hcaptcha|captcha-delivery|arkoselabs|funcaptcha|px-captcha|geetest)\.com|([\w-]+\.)*(px-cloud|perimeterx)\.net)$/.test(window.origin)) return;
  Object.defineProperty(Document.prototype, 'cookie', { get: () => '', set: () => {}, configurable: false, enumerable: true });
})();
