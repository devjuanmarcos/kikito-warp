if (!window.__kikito) {
  const kikito = { refs: [], base: null, key: null, before: null, picked: null, touched: null };
  Object.defineProperty(window, '__kikito', { value: kikito, enumerable: false });

  const INTERACTIVE = 'a[href],button,input,select,textarea,summary,[role=button],[role=link],' +
    '[role=checkbox],[role=radio],[role=tab],[role=menuitem],[role=option],[role=switch],' +
    '[role=textbox],[role=combobox],[contenteditable=""],[contenteditable=true],[onclick],[tabindex]';
  const NATIVE = ['date', 'time', 'datetime-local', 'month', 'week', 'color', 'range'];
  const FIELDS = 'input,select,textarea,[contenteditable=""],[contenteditable=true]';
  const REPEATED = 'tr,li,article,[role=row],[role=listitem]';
  const BUTTONS = ['button', 'submit', 'reset', 'image'];
  const MODIFIERS = ['Control', 'Shift', 'Alt', 'Meta'];

  const clean = (text, limit) => (text || '').trim().replace(/\s+/g, ' ').slice(0, limit);
  const plain = text => clean(text, 1e6).normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
  const isInput = el => el.tagName === 'INPUT';

  const frameDocument = el => {
    if (el.tagName !== 'IFRAME' && el.tagName !== 'FRAME') return null;
    try { return el.contentDocument && el.contentDocument.body ? el.contentDocument : null; }
    catch { return null; }
  };

  // The document (or element) plus the open shadow roots and same-origin frames inside it.
  function* roots(root) {
    yield root;
    for (const el of root.querySelectorAll('*')) {
      if (el.shadowRoot) yield* roots(el.shadowRoot);
      const inner = frameDocument(el);
      if (inner) yield* roots(inner);
    }
  }

  const visible = el => {
    const r = el.getBoundingClientRect();
    const style = el.ownerDocument.defaultView.getComputedStyle(el);
    return r.width > 0 && r.height > 0 && style.visibility !== 'hidden' && style.display !== 'none';
  };

  const label = el => {
    const labelled = (el.getAttribute('aria-labelledby') || '').split(/\s+/).filter(Boolean)
      .map(id => el.getRootNode().getElementById?.(id)?.textContent || '').join(' ');
    const image = el.querySelector?.('img[alt],svg[aria-label]');
    const text = isInput(el) && BUTTONS.includes(el.type) ? el.value
      : ['INPUT', 'SELECT', 'TEXTAREA'].includes(el.tagName)
        ? [...(el.labels || [])].map(l => l.innerText).join(' ') : el.innerText;
    return clean(el.getAttribute('aria-label') || labelled || text || el.placeholder || el.title
      || image?.getAttribute('alt') || image?.getAttribute('aria-label') || el.name || el.alt, 100);
  };

  const describe = el => {
    if (!el || !el.tagName) return 'página';
    const name = label(el);
    return `<${el.tagName.toLowerCase()}${el.id ? '#' + el.id : ''}>${name ? ` "${name}"` : ''}`;
  };

  const textOf = root => {
    const own = root.body || root;
    if (own.innerText !== undefined) return own.innerText;
    if (root.host) {
      return [...root.children].filter(el => !['STYLE', 'SCRIPT', 'TEMPLATE'].includes(el.tagName))
        .map(el => el.innerText || '').join('\n');
    }
    return own.textContent || '';
  };

  const fullText = root => {
    const parts = [];
    for (const inner of roots(root)) {
      const holder = inner.host || (inner !== root && inner.defaultView?.frameElement);
      if (holder && !visible(holder) && !inner.host) continue;
      const text = textOf(inner);
      if (text.trim()) parts.push(text);
    }
    return parts.join('\n');
  };

  const isDisabled = el => el.matches(':disabled') || el.getAttribute('aria-disabled') === 'true';

  const fieldKind = el => {
    if (el.tagName === 'SELECT') return 'select';
    if (el.tagName === 'TEXTAREA') return 'text';
    if (isInput(el)) {
      if (NATIVE.includes(el.type)) return 'native';
      if (el.type === 'file') return 'file';
      if (el.type === 'checkbox' || el.type === 'radio') return 'toggle';
      return BUTTONS.includes(el.type) || el.type === 'hidden' ? 'other' : 'text';
    }
    return el.isContentEditable ? 'editable' : 'other';
  };

  const valueOf = el => {
    if (el.type === 'password') return '•'.repeat(el.value.length);
    if (el.tagName === 'SELECT') return [...el.selectedOptions].map(o => clean(o.label, 200)).join(', ');
    return 'value' in el ? String(el.value) : el.innerText;
  };

  // The visible interactive elements inside `base`, outermost documents first.
  function* interactive(base) {
    for (const root of roots(base)) {
      if (root === base && root !== document && root.matches(INTERACTIVE) && visible(root)) yield root;
      for (const el of root.querySelectorAll(INTERACTIVE)) {
        const file = isInput(el) && el.type === 'file';
        if (isInput(el) && el.type === 'hidden' || !file && !visible(el)) continue;
        yield el;
      }
    }
  }

  const kindOf = el => [el.tagName, el.getAttribute('type') || el.getAttribute('role') || '', label(el),
    el.id, el.getAttribute('name') || '', el.getAttribute('href') || ''].join('\u0001');

  const rowText = el => clean(el.closest(REPEATED)?.textContent, 300);

  // What tells an element from the others, including the row or item it is in.
  const signature = el => `${kindOf(el)}\u0001${rowText(el)}`;

  // Lists that recycle their rows show another item in the same element. Its own name is left out:
  // a button may well go from "Seguir" to "Seguindo".
  const subject = el => `${el.getAttribute('href') || ''}\u0001${rowText(el)}`;

  // Numbers go on from those of the documents this page had before, so an old one never names an
  // element of this one.
  kikito.start = first => { kikito.base ??= first; };
  const entryOf = ref => kikito.refs[ref - 1 - kikito.base];

  // An element keeps its number for as long as the document lasts.
  const numbers = new WeakMap();
  const number = el => {
    if (!numbers.has(el)) {
      const place = kikito.refs.push({ el: new WeakRef(el), signature: null, subject: subject(el) });
      numbers.set(el, kikito.base + place);
    }
    return numbers.get(el);
  };

  // Notes the element about to be used. One named by number has to be about what it was when the
  // agent read it.
  kikito.same = (el, byNumber) => {
    const ref = byNumber ? numbers.get(el) : null;
    if (ref && entryOf(ref).subject !== subject(el)) {
      const row = clean(rowText(el), 80);
      throw new Error(`o elemento ${ref} mudou desde a leitura: agora é ${describe(el)}`
        + `${row ? ` em "${row}"` : ''}. Rode browser_read e confira o número`);
    }
    kikito.touched = el;
    return true;
  };

  // The agent is told what its own action changed around the element it used.
  const acknowledge = () => {
    const el = kikito.touched;
    kikito.touched = null;
    if (!el) return;
    const row = el.closest(REPEATED);
    for (const entry of kikito.refs) {
      const other = entry.el.deref();
      if (other && (other === el || row?.contains(other))) entry.subject = subject(other);
    }
  };

  // Pages often replace an element by an equal one. Only one that had no equal when it was read
  // can be found again: with two alike, the number could end up on the wrong one.
  const again = ref => {
    const entry = entryOf(ref);
    if (!entry?.signature) return null;
    const alike = [];
    for (const el of interactive(document)) if (signature(el) === entry.signature) alike.push(el);
    if (alike.length !== 1) return null;
    entry.el = new WeakRef(alike[0]);
    numbers.set(alike[0], ref);
    return alike[0];
  };

  kikito.find = (ref, selector) => {
    if (ref !== null) {
      const known = entryOf(ref)?.el.deref();
      const el = known?.isConnected ? known : again(ref);
      if (!el) {
        throw new Error(`o elemento ${ref} não existe mais nesta página: rode browser_read e use os números novos`);
      }
      return el;
    }
    for (const root of roots(document)) {
      const el = root.querySelector(selector);
      if (el) return el;
    }
    throw new Error(`nenhum elemento casa com ${selector}: confira com browser_read`);
  };

  // The visible interactive element with this name; an exact name wins over one that contains it.
  kikito.named = name => {
    const wanted = plain(name);
    const seen = [...interactive(document)].filter(visible).map(el => [el, plain(label(el))]);
    let found = seen.filter(([, text]) => text === wanted);
    if (!found.length) found = seen.filter(([, text]) => text.includes(wanted));
    found = found.map(([el]) => el);
    found = found.filter(el => !found.some(other => other !== el && el.contains(other)));
    if (!found.length) {
      throw new Error(`nenhum elemento se chama "${name}": confira com browser_read`);
    }
    if (found.length > 1) {
      throw new Error(`${found.length} elementos se chamam "${name}": use o ref de browser_read`);
    }
    return found[0];
  };

  kikito.active = () => {
    let el = document.activeElement;
    for (;;) {
      const inner = el && (el.shadowRoot || frameDocument(el));
      if (!inner || !inner.activeElement) return el;
      el = inner.activeElement;
    }
  };

  // Keeps in `picked` the field at a point of the visible area.
  kikito.pick = (x, y) => {
    let root = document, hit = null;
    for (;;) {
      const inner = root.elementFromPoint(x, y);
      if (!inner || inner === hit) break;
      hit = inner;
      const frame = frameDocument(hit);
      if (frame) {
        const box = hit.getBoundingClientRect();
        x -= box.left + hit.clientLeft;
        y -= box.top + hit.clientTop;
      }
      root = frame || hit.shadowRoot;
      if (!root) break;
    }
    kikito.picked = hit && (hit.closest(FIELDS) || hit.closest('label')?.control);
    if (!kikito.picked) {
      throw new Error(`não há campo nesse ponto, e sim ${hit ? describe(hit) : 'nada'}: confira com browser_screenshot`);
    }
    return true;
  };

  kikito.field = el => ({
    kind: fieldKind(el),
    type: el.type || el.tagName.toLowerCase(),
    name: describe(el),
    disabled: el.matches(':disabled'),
    readonly: !!el.readOnly,
    multiple: !!el.multiple,
  });

  kikito.read = ({ offset, query, scope, maxText, maxElements, first }) => {
    kikito.start(first);
    const base = scope || document;
    const wanted = plain(query);
    const elements = [];
    const listed = [];
    const alike = new Map();
    let matched = 0;
    for (const el of interactive(base)) {
      const own = signature(el);
      alike.set(own, (alike.get(own) || 0) + 1);
      const item = { ref: 0, tag: el.tagName.toLowerCase(), label: label(el) };
      const kind = el.getAttribute('type') || el.getAttribute('role');
      if (kind) item.type = kind;
      if (el.href) item.href = String(el.href);
      if (wanted && !plain(`${item.label} ${item.type || ''} ${item.href || ''} ${el.name || ''} ${el.id}`)
        .includes(wanted)) continue;
      if (++matched > maxElements) continue;
      item.ref = number(el);
      listed.push([item.ref, own]);
      const field = fieldKind(el);
      if (['text', 'native', 'select'].includes(field)) {
        const value = valueOf(el);
        if (value) item.value = value.slice(0, 200);
      }
      if (field === 'select') {
        item.options = [...el.options].slice(0, 30).map(o => clean(o.label, 80));
        if (el.options.length > 30) item.options.push(`… mais ${el.options.length - 30}`);
      }
      if (el.checked || el.getAttribute('aria-checked') === 'true') item.checked = true;
      if (el.getAttribute('aria-expanded')) item.expanded = el.getAttribute('aria-expanded') === 'true';
      if (isDisabled(el)) item.disabled = true;
      const r = el.getBoundingClientRect();
      if (!(r.bottom > 0 && r.top < el.ownerDocument.defaultView.innerHeight)) item.offscreen = true;
      elements.push(item);
    }
    // A partial reading does not know whether there are equal elements elsewhere.
    for (const [ref, own] of listed) {
      const entry = entryOf(ref);
      entry.signature = !scope && alike.get(own) === 1 ? own : null;
      entry.subject = subject(entry.el.deref());
    }
    const text = fullText(base);
    const page = {
      url: location.href, title: document.title, readyState: document.readyState,
      scroll: { y: Math.round(scrollY), height: document.documentElement.scrollHeight, viewport: innerHeight },
      text: text.slice(offset, offset + maxText), elements,
    };
    if (offset + maxText < text.length) page.next_offset = offset + maxText;
    if (matched > elements.length) {
      page.elements_note = `mostrando ${elements.length} de ${matched} elementos; use query para filtrar pelo nome`;
    }
    return page;
  };

  kikito.point = el => {
    el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
    // The center of a link broken over two lines may fall outside both.
    const boxes = [...el.getClientRects()].filter(r => r.width > 0 && r.height > 0);
    const box = boxes.length > 1 ? boxes[0] : el.getBoundingClientRect();
    let x = box.left + box.width / 2, y = box.top + box.height / 2;
    let left = box.left, top = box.top;
    let target = el, cover = null;
    for (;;) {
      const root = target.getRootNode();
      const hit = (root.elementFromPoint ? root : target.ownerDocument).elementFromPoint(x, y);
      if (!hit || !(hit === target || target.contains(hit) || hit.contains(target))) {
        cover ??= hit ? describe(hit) : 'fora da área visível';
      }
      const frame = target.ownerDocument.defaultView.frameElement;
      if (!frame) break;
      frame.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
      const r = frame.getBoundingClientRect();
      const dx = r.left + frame.clientLeft, dy = r.top + frame.clientTop;
      x += dx; y += dy; left += dx; top += dy;
      target = frame;
    }
    const whole = el.getBoundingClientRect();
    return {
      x, y, left, top, w: whole.width, h: whole.height, cover, name: describe(el),
      disabled: el.matches(':disabled'), kind: fieldKind(el),
      view: { w: innerWidth, h: innerHeight },
    };
  };

  kikito.click = el => { el.click(); return true; };

  kikito.prepare = (el, clear) => {
    el.focus();
    if (fieldKind(el) === 'editable') {
      const selection = el.ownerDocument.getSelection();
      selection.selectAllChildren(el);
      if (!clear) selection.collapseToEnd();
    } else if (clear) {
      el.select();
    } else {
      try { el.setSelectionRange(el.value.length, el.value.length); } catch {}
    }
    return true;
  };

  kikito.value = valueOf;

  kikito.accepts = (el, text) => {
    const squash = value => value.replace(/\s+/g, '');
    return squash('value' in el ? String(el.value) : el.innerText).includes(squash(text));
  };

  const announce = el => {
    for (const type of ['input', 'change']) {
      el.dispatchEvent(new Event(type, { bubbles: true, composed: true }));
    }
  };

  kikito.choose = (el, text) => {
    const options = [...el.options];
    const option = options.find(o => o.value === text) || options.find(o => plain(o.label) === plain(text));
    if (!option) {
      const names = options.slice(0, 50).map(o => clean(o.label, 80)).join(' | ');
      throw new Error(`a lista não tem a opção "${text}". Opções: ${names}`);
    }
    if (option.disabled) throw new Error(`a opção "${text}" está desativada`);
    el.focus();
    el.selectedIndex = option.index;
    announce(el);
    return valueOf(el);
  };

  kikito.assign = (el, text) => {
    const view = el.ownerDocument.defaultView;
    const before = el.value;
    const set = Object.getOwnPropertyDescriptor(view.HTMLInputElement.prototype, 'value').set;
    set.call(el, text);
    const rejected = text !== '' && (el.value === ''
      || el.type === 'color' && el.value !== text.toLowerCase());
    if (rejected) {
      set.call(el, before);
      const examples = { date: '2026-12-24', time: '14:30', 'datetime-local': '2026-12-24T14:30',
        month: '2026-12', week: '2026-W52', color: '#3b82f6', range: '50' };
      throw new Error(`o campo ${describe(el)} é do tipo ${el.type} e não aceitou "${text}". Formato: ${examples[el.type]}`);
    }
    el.focus();
    announce(el);
    return el.value;
  };

  const stateOf = el => ({
    checked: !!el.checked || el.getAttribute('aria-checked') === 'true',
    expanded: el.getAttribute('aria-expanded') === 'true',
    selected: el.getAttribute('aria-selected') === 'true',
    disabled: isDisabled(el),
  });

  const survey = () => {
    const elements = new Map();
    for (const el of interactive(document)) elements.set(el, { kind: kindOf(el), state: stateOf(el) });
    const lines = fullText(document).split('\n').map(line => clean(line, 200)).filter(Boolean);
    return { lines: lines.slice(0, 5000), elements };
  };

  // What is in `list` more often than in `other`.
  const beyond = (list, other) => {
    const left = new Map();
    for (const item of other) left.set(item, (left.get(item) || 0) + 1);
    return list.filter(item => {
      const count = left.get(item) || 0;
      left.set(item, count - 1);
      return count <= 0;
    });
  };

  const shortened = (list, limit) => list.length > limit
    ? [...list.slice(0, limit), `… mais ${list.length - limit}`] : list;

  // Resolves once the page stops changing, at most 400 ms from now.
  const quiet = () => new Promise(resolve => {
    const finish = () => { observer.disconnect(); clearTimeout(pause); clearTimeout(limit); resolve(); };
    let pause = setTimeout(finish, 60);
    const limit = setTimeout(finish, 400);
    const observer = new MutationObserver(() => { clearTimeout(pause); pause = setTimeout(finish, 60); });
    observer.observe(document, { subtree: true, childList: true, characterData: true, attributes: true });
  });

  kikito.mark = first => {
    kikito.start(first);
    kikito.before = survey();
    return true;
  };

  // What the page shows now that it did not at `mark`, and the reverse.
  kikito.changes = async () => {
    const before = kikito.before;
    kikito.before = null;
    await quiet();
    acknowledge();
    const now = survey();
    const result = {};
    const added = beyond(now.lines, before.lines);
    const removed = beyond(before.lines, now.lines);
    if (added.length) result.text_added = shortened(added, 20);
    if (removed.length) result.text_removed = shortened(removed, 10);
    const fresh = [...now.elements].filter(([el]) => !before.elements.has(el));
    const gone = [...before.elements].filter(([el]) => !now.elements.has(el));
    // An element replaced by an equal one did not change for who looks at the page.
    const kinds = list => list.map(([, { kind }]) => kind);
    const newKinds = beyond(kinds(fresh), kinds(gone));
    const elements = [];
    for (const [el, { kind }] of fresh) {
      const place = newKinds.indexOf(kind);
      if (place < 0) continue;
      newKinds.splice(place, 1);
      const item = { ref: number(el), tag: el.tagName.toLowerCase(), label: label(el) };
      const type = el.getAttribute('type') || el.getAttribute('role');
      if (type) item.type = type;
      elements.push(item);
      if (elements.length === 20) break;
    }
    if (elements.length) result.elements_added = elements;
    if (newKinds.length) result.elements_added_note = `mais ${newKinds.length}; veja com browser_read`;
    const missing = beyond(kinds(gone), kinds(fresh)).length;
    if (missing) result.elements_removed = missing;
    const states = [];
    for (const [el, { state }] of now.elements) {
      const old = before.elements.get(el)?.state;
      const changed = old && Object.keys(state).filter(name => state[name] !== old[name]);
      if (!changed?.length) continue;
      states.push({ ref: number(el), label: label(el),
        ...Object.fromEntries(changed.map(name => [name, state[name]])) });
    }
    if (states.length) result.states = states.slice(0, 20);
    return Object.keys(result).length ? result : 'nada visível mudou até agora';
  };

  // Records the next key a page receives; keys typed into another site's frame are out of reach.
  kikito.expectKey = modifierOnly => {
    kikito.key = null;
    const target = kikito.active();
    if (target?.tagName === 'IFRAME' && !frameDocument(target)) return 'frame';
    const views = new Set([window, target?.ownerDocument?.defaultView || window]);
    const seen = event => {
      if (!modifierOnly && MODIFIERS.includes(event.key)) return;
      kikito.key = { target: describe(event.composedPath()[0]) };
      for (const view of views) view.removeEventListener('keydown', seen, true);
    };
    for (const view of views) view.addEventListener('keydown', seen, true);
    return 'page';
  };

  kikito.includes = text => document.body !== null
    && (document.body.innerText.includes(text) || fullText(document).includes(text));

  kikito.exists = selector => {
    for (const root of roots(document)) if (root.querySelector(selector)) return true;
    return false;
  };

  kikito.fileInputs = () => {
    const found = [];
    for (const root of roots(document)) found.push(...root.querySelectorAll('input[type=file]'));
    return found;
  };
}
