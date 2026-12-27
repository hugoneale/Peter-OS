// Runs before our other scripts, in the same private space, in every part of a
// page. WebView2 opens some boxes as windows of their own, which would come up
// in the wrong place, so those are shown by the main screen instead.
// The way to the main screen is put in by hand soon after the page opens, so what
// is said before then waits for it.
const companionUnsaid = [];
const companionSay = (text) => { window.companionTell ? companionTell(text) : companionUnsaid.push(text); };
window.companionHeard = () => { if (window.companionTell) for (const text of companionUnsaid.splice(0)) companionTell(text); };
window.webkit = { messageHandlers: { companion: { postMessage: companionSay } } };
window.companionTab = TAB;
(() => {
  const tell = (message) => companionSay(JSON.stringify({ tab: window.companionTab, ...message }));
  // This also works on websites that forbid styles they did not make themselves.
  const bars = new CSSStyleSheet();
  bars.replaceSync(BARS + 'input::-webkit-calendar-picker-indicator{display:none!important}');
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, bars];
  addEventListener('companion-print', () => tell({ print: true }));
  let list, items = [];
  const open = (box) => {
    list = box;
    items = [];
    const add = (option, on) => items.push({ option, name: option.label || option.text, on: on && !option.disabled, chosen: option.selected });
    for (const child of box.children) {
      if (child.tagName === 'OPTION') add(child, true);
      if (child.tagName !== 'OPTGROUP') continue;
      items.push({ option: null, name: child.label, on: false, chosen: false });
      for (const option of child.children) if (option.tagName === 'OPTION') add(option, !child.disabled);
    }
    tell({ list: items.map(({ name, on, chosen }) => ({ name, on, chosen })) });
  };
  const listAt = (event) => {
    const box = event.composedPath().find((box) => box.tagName === 'SELECT');
    return event.isTrusted && box && !box.multiple && box.size < 2 && !box.disabled ? box : null;
  };
  addEventListener('mousedown', (event) => {
    const box = listAt(event);
    if (!box) return;
    event.preventDefault();
    box.focus();
    open(box);
  }, true);
  addEventListener('keydown', (event) => {
    const box = listAt(event);
    if (!box || !([' ', 'Enter', 'F4'].includes(event.key) || event.altKey && ['ArrowDown', 'ArrowUp'].includes(event.key))) return;
    event.preventDefault();
    open(box);
  }, true);
  window.companionPick = (index) => {
    const option = items[index]?.option;
    if (!option?.isConnected || option.selected) return;
    option.selected = true;
    for (const kind of ['input', 'change']) list.dispatchEvent(new Event(kind, { bubbles: true }));
  };
  // Choosing a colour needs a window of the engine's own.
  addEventListener('click', (event) => { if (event.composedPath()[0]?.type === 'color') event.preventDefault(); }, true);
  // Suggestions from the website would be a window of their own too.
  addEventListener('focusin', (event) => event.composedPath()[0]?.removeAttribute?.('list'), true);
})();
