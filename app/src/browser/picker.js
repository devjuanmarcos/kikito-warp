// Lets the user point at elements of the page. Resolves to what was chosen, or null when cancelled.
new Promise((resolve) => {
  const ACCENT = '#19AAD8';
  const LIMIT = 10;
  const BLOCKED = [
    'pointerdown', 'pointerup', 'mousedown', 'mouseup', 'click', 'auxclick', 'dblclick',
    'contextmenu', 'touchstart', 'touchend',
  ];
  if (typeof window.__kikitoPick === 'function') window.__kikitoPick();

  const host = document.createElement('div');
  host.style.cssText =
    'all:initial;position:fixed;inset:0;width:auto;height:auto;margin:0;padding:0;border:0;' +
    'background:none;overflow:hidden;cursor:crosshair;z-index:2147483647';
  const shadow = host.attachShadow({ mode: 'closed' });
  const boxStyle =
    `position:fixed;display:none;box-sizing:border-box;border:2px solid ${ACCENT};` +
    'border-radius:4px;background:rgba(25,170,216,.18);pointer-events:none';
  const addBox = () => {
    const box = document.createElement('div');
    box.style.cssText = boxStyle;
    shadow.append(box);
    return box;
  };
  const hover = addBox();
  const tip = document.createElement('div');
  tip.style.cssText =
    'position:fixed;display:none;max-width:420px;overflow:hidden;text-overflow:ellipsis;' +
    'white-space:nowrap;padding:4px 8px;border-radius:4px;background:#111;color:#fff;' +
    'font:12px/16px system-ui,sans-serif;pointer-events:none';
  shadow.append(tip);
  document.documentElement.append(host);
  // The top layer keeps the highlight above open dialogs.
  try {
    host.popover = 'manual';
    host.showPopover();
  } catch {}

  const attempt = (read) => {
    try {
      return read() ?? null;
    } catch {
      return null;
    }
  };
  const isUnique = (selector) =>
    attempt(() => document.querySelectorAll(selector).length === 1) === true;
  const plain = (name) => /^[A-Za-z_][\w-]{0,40}$/.test(name);

  const selectorOf = (element) => {
    let path = '';
    for (let node = element; node instanceof Element; node = node.parentElement) {
      const tag = CSS.escape(node.localName);
      const join = (part) => (path ? `${part} > ${path}` : part);
      if (node.id && isUnique(`#${CSS.escape(node.id)}`)) {
        return join(`#${CSS.escape(node.id)}`);
      }
      for (const name of ['data-testid', 'data-test', 'data-cy', 'name']) {
        const value = node.getAttribute(name);
        if (value && /^[\w.:-]{1,60}$/.test(value)) {
          const own = `${tag}[${name}="${value}"]`;
          if (isUnique(own)) return join(own);
        }
      }
      const classes = [...node.classList].filter(plain).slice(0, 2);
      let part = tag + classes.map((name) => `.${CSS.escape(name)}`).join('');
      if (isUnique(join(part))) return join(part);
      const twins = [...(node.parentElement?.children ?? [])].filter(
        (sibling) => sibling.localName === node.localName,
      );
      if (twins.length > 1) part = `${tag}:nth-of-type(${twins.indexOf(node) + 1})`;
      path = join(part);
      if (isUnique(path)) return path;
    }
    return path;
  };

  // What was typed in a field stays out: it may be a password.
  const nameOf = (element) => {
    const text =
      element.getAttribute('aria-label') ||
      element.getAttribute('alt') ||
      element.getAttribute('placeholder') ||
      element.getAttribute('title') ||
      (element.matches('input,textarea,select') ? element.labels?.[0]?.innerText : element.innerText) ||
      '';
    return text.replace(/\s+/g, ' ').trim().slice(0, 80);
  };

  const reactOrigin = (element) => {
    const key = Object.keys(element).find((name) => name.startsWith('__reactFiber$'));
    if (!key) return null;
    const own = element[key];
    let component = null;
    for (let fiber = own.return; fiber && !component; fiber = fiber.return) {
      const type = fiber.type?.render ?? fiber.type?.type ?? fiber.type;
      if (typeof type === 'function') component = type.displayName || type.name || null;
    }
    let source = null;
    if (own._debugSource) {
      source = `${own._debugSource.fileName}:${own._debugSource.lineNumber}`;
    } else {
      const frame = String(own._debugStack?.stack ?? '')
        .match(/https?:\/\/[^\s)]+/g)
        ?.find((url) => !/node_modules|\/\.vite\/|\/_next\//.test(url));
      if (frame) source = new URL(frame.replace(/(:\d+){1,2}$/, '')).pathname;
    }
    return { component, source };
  };
  const originOf = (element) => {
    const react = attempt(() => reactOrigin(element));
    if (react) return react;
    const vue = attempt(() => element.__vueParentComponent.type);
    if (vue) return { component: vue.name || vue.__name || null, source: vue.__file || null };
    const svelte = attempt(() => element.__svelte_meta.loc);
    if (svelte) return { component: null, source: `${svelte.file}:${svelte.line}` };
    return { component: null, source: null };
  };
  const describe = (element) => {
    const area = element.getBoundingClientRect();
    return {
      tag: element.localName,
      selector: selectorOf(element),
      name: attempt(() => nameOf(element)) ?? '',
      width: Math.round(area.width),
      height: Math.round(area.height),
      ...originOf(element),
    };
  };

  let under = null;
  let frame = 0;
  const chosen = new Map();
  const elementAt = (x, y) =>
    document.elementsFromPoint(x, y).find((element) => element !== host) ?? null;
  const place = (box, element) => {
    const area = element.getBoundingClientRect();
    box.style.display = 'block';
    box.style.left = `${area.left - 2}px`;
    box.style.top = `${area.top - 2}px`;
    box.style.width = `${area.width + 4}px`;
    box.style.height = `${area.height + 4}px`;
    return area;
  };
  const draw = () => {
    for (const [element, box] of chosen) place(box, element);
    if (under?.isConnected) {
      const area = place(hover, under);
      tip.style.display = 'block';
      tip.style.left = `${Math.max(4, Math.min(area.left, innerWidth - tip.offsetWidth - 4))}px`;
      const above = area.top - tip.offsetHeight - 6;
      const below = Math.min(area.bottom + 6, innerHeight - tip.offsetHeight - 4);
      tip.style.top = `${above >= 4 ? above : below}px`;
    } else {
      hover.style.display = 'none';
      tip.style.display = 'none';
    }
    frame = requestAnimationFrame(draw);
  };
  const aim = (event) => {
    const element = elementAt(event.clientX, event.clientY);
    if (element === under) return;
    under = element;
    if (!element) return;
    const area = element.getBoundingClientRect();
    const classes = [...element.classList].slice(0, 2).map((name) => `.${name}`).join('');
    const name = attempt(() => nameOf(element))?.slice(0, 40);
    tip.textContent =
      `${element.localName}${classes}${name ? ` · ${name}` : ''} · ` +
      `${Math.round(area.width)} × ${Math.round(area.height)}`;
  };

  const finish = (elements) => {
    const picked = elements && elements.length ? elements.map(describe) : null;
    cancelAnimationFrame(frame);
    host.remove();
    delete window.__kikitoPick;
    removeEventListener('pointermove', move, true);
    removeEventListener('keydown', key, true);
    removeEventListener('wheel', wheel, true);
    // The click that ends the selection still has events on their way to the page.
    setTimeout(() => {
      for (const type of BLOCKED) removeEventListener(type, block, true);
    }, 100);
    resolve(picked);
  };
  const block = (event) => {
    event.preventDefault();
    event.stopImmediatePropagation();
    if (!host.isConnected) return;
    if (event.type === 'pointerdown') aim(event);
    if (event.type !== 'pointerup' || event.button !== 0) return;
    aim(event);
    if (!under) return;
    if (!event.shiftKey) {
      finish([...new Set([...chosen.keys(), under])]);
    } else if (chosen.has(under)) {
      chosen.get(under).remove();
      chosen.delete(under);
    } else if (chosen.size < LIMIT - 1) {
      chosen.set(under, addBox());
    }
  };
  const move = (event) => {
    event.stopImmediatePropagation();
    aim(event);
  };
  const key = (event) => {
    event.preventDefault();
    event.stopImmediatePropagation();
    if (event.key === 'Escape') finish(null);
    if (event.key === 'Enter') finish([...chosen.keys()]);
  };
  // The cover would keep the wheel from the lists and panels under it.
  const wheel = (event) => {
    let node = elementAt(event.clientX, event.clientY);
    for (; node && node !== document.documentElement; node = node.parentElement) {
      const scrolls = /auto|scroll/.test(getComputedStyle(node).overflowY);
      if (scrolls && node.scrollHeight > node.clientHeight) {
        event.preventDefault();
        node.scrollBy(event.deltaX, event.deltaY);
        break;
      }
    }
    under = null;
  };
  addEventListener('pointermove', move, true);
  addEventListener('keydown', key, true);
  addEventListener('wheel', wheel, { capture: true, passive: false });
  for (const type of BLOCKED) addEventListener(type, block, { capture: true, passive: false });
  Object.defineProperty(window, '__kikitoPick', {
    configurable: true,
    value: () => finish(null),
  });
  draw();
})
