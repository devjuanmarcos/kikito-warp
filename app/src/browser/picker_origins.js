// Which component and source file each selector comes from, as far as a development build says.
// Runs in the world of the page, where frameworks keep it: the answer is only a hint.
((selectors) => {
  const OWNERS = 3;
  const LIBRARY = /node_modules|\/\.vite\/|\/_next\//;
  const attempt = (read) => {
    try {
      return read() ?? null;
    } catch {
      return null;
    }
  };
  const find = (selector) =>
    selector
      .split(' >>> ')
      .reduce((root, part) => (root.shadowRoot ?? root).querySelector(part), document);

  const sourceOf = (fiber) => {
    const file = fiber._debugSource?.fileName;
    if (file) return LIBRARY.test(file) ? null : `${file}:${fiber._debugSource.lineNumber}`;
    // React 19 gives a position in the compiled file, so only the file is worth showing.
    const frame = String(fiber._debugStack?.stack ?? '')
      .match(/https?:\/\/[^\s)]+/g)
      ?.find((url) => !LIBRARY.test(url));
    return frame ? new URL(frame.replace(/(:\d+){1,2}$/, '')).pathname : null;
  };
  const reactOrigin = (element) => {
    const key = Object.keys(element).find((name) => name.startsWith('__reactFiber$'));
    if (!key) return null;
    const owners = [];
    let source = null;
    for (let fiber = element[key]; fiber && owners.length < OWNERS; fiber = fiber.return) {
      source ??= attempt(() => sourceOf(fiber));
      const type = fiber.type?.render ?? fiber.type?.type ?? fiber.type;
      const name = typeof type === 'function' && (type.displayName || type.name);
      // Shorter names come from a minifier.
      if (name && name.length > 2 && !owners.includes(name)) owners.push(name);
    }
    return { component: owners.join(' < ') || null, source };
  };
  const vueOrigin = (element) => {
    const type = element.__vueParentComponent?.type;
    return type && { component: type.name || type.__name || null, source: type.__file || null };
  };
  const svelteOrigin = (element) => {
    const loc = element.__svelte_meta?.loc;
    return loc && { component: null, source: `${loc.file}:${loc.line}` };
  };

  return selectors.map((selector) => {
    // Markup the framework did not create belongs to the nearest element it did.
    for (let element = attempt(() => find(selector)); element; element = element.parentElement) {
      const origin =
        attempt(() => reactOrigin(element)) ??
        attempt(() => vueOrigin(element)) ??
        attempt(() => svelteOrigin(element));
      if (origin) return origin;
    }
    return { component: null, source: null };
  });
})
