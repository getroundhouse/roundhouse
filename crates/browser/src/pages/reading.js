// What the page shows, read in it without changing it: its text as a person reads it, with each link's address, and
// the signs of a challenge or a refusal. It returns an object of strings, numbers and booleans, by value. Called with
// the most characters of an address, past which it's cut and ends with `…`.
((longestAddress) => {
  // Each line holds at most this much, so a page of one long line can still be cut where a line ends.
  const LONGEST_LINE = 2000;
  // More than any limit the hub keeps, so a huge page isn't copied out whole.
  const MOST = 2000000;
  const SKIPPED = new Set(['script', 'style', 'noscript', 'template', 'svg', 'canvas', 'iframe', 'object', 'head']);
  const parts = [];
  let length = 0;
  const say = (text) => {
    parts.push(text);
    length += text.length;
  };
  const words = (text) => text.replace(/\s+/g, ' ');
  // An address on the page's site is given as its path, query and fragment, as a page's `href` often is. One the
  // browser can't read, such as `http://`, is given as the page wrote it.
  const address = (href) => {
    let given = href;
    try {
      const url = new URL(href);
      if (url.origin !== 'null' && url.origin === location.origin) given = url.pathname + url.search + url.hash;
    } catch {}
    return given.length > longestAddress ? `${given.slice(0, longestAddress)}…` : given;
  };
  const shown = (element) =>
    !element.checkVisibility || element.checkVisibility({ visibilityProperty: true, opacityProperty: false });
  const walk = (node) => {
    if (length > MOST) return;
    if (node.nodeType === Node.TEXT_NODE) {
      say(words(node.data));
      return;
    }
    if (node.nodeType !== Node.ELEMENT_NODE && node.nodeType !== Node.DOCUMENT_FRAGMENT_NODE) return;
    if (node.nodeType === Node.ELEMENT_NODE) {
      const name = node.localName;
      if (SKIPPED.has(name) || !shown(node)) return;
      if (name === 'br') return say('\n');
      if (name === 'a' && node.href && !node.href.startsWith('javascript:')) {
        const text = words(node.innerText || node.getAttribute('aria-label') || '').trim();
        if (text) say(` [${text}](${address(node.href)}) `);
        return;
      }
      if (name === 'input' && ['text', 'search', 'email', 'url', 'tel', 'number'].includes(node.type) && node.value) {
        return say(` [${node.type} field: ${words(node.value)}] `);
      }
      if (name === 'img' && node.alt) return say(` ${words(node.alt)} `);
      const display = getComputedStyle(node).display;
      const block = !display.startsWith('inline') && display !== 'contents';
      if (block) say('\n');
      if (name === 'li') say('- ');
      if (name === 'td' || name === 'th') say(' | ');
      for (const child of (node.shadowRoot || node).childNodes) walk(child);
      if (block) say('\n');
      return;
    }
    for (const child of node.childNodes) walk(child);
  };
  if (document.body) walk(document.body);
  const lines = parts.join('').split('\n').map((line) => line.replace(/ +/g, ' ').trim());
  const kept = [];
  for (const line of lines) {
    for (let at = 0; at < line.length; at += LONGEST_LINE) kept.push(line.slice(at, at + LONGEST_LINE));
  }
  const text = kept.join('\n').trim();
  const head = `${document.title}\n${text.slice(0, 600)}`;
  const navigation = performance.getEntriesByType('navigation')[0];
  const short = text.length < 2000;
  const challenge =
    short &&
    (/just a moment|checking your browser|checking if the site connection is secure|verify(ing)? you are (a )?human|performing security verification|please wait while we verify|press (&|and) hold/i.test(
      head,
    ) ||
      !!document.querySelector('#challenge-form, #challenge-running, #cf-challenge-running, #px-captcha'));
  const refused =
    short &&
    /access denied|you have been blocked|unusual traffic|request blocked|pardon our interruption|access to this page has been denied|robot check|are you a robot/i.test(
      head,
    );
  return {
    address: location.href,
    title: document.title,
    loading: document.readyState !== 'complete',
    text,
    status: navigation && navigation.responseStatus ? navigation.responseStatus : 0,
    challenge,
    refused,
  };
})
