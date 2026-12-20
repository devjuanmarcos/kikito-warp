export async function connectRaw(port) {
  const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const sockets = [];
  const pages = await Promise.all(targets.filter(target => target.type === 'page').map(async target => {
    const socket = new WebSocket(target.webSocketDebuggerUrl);
    sockets.push(socket);
    const pending = new Map();
    let nextId = 0;
    socket.addEventListener('message', message => {
      const packet = JSON.parse(message.data);
      const receiver = pending.get(packet.id);
      if (!receiver) return;
      pending.delete(packet.id);
      clearTimeout(receiver.timer);
      if (packet.error) receiver.reject(new Error(JSON.stringify(packet.error)));
      else receiver.resolve(packet.result);
    });
    socket.addEventListener('close', () => {
      for (const receiver of pending.values()) { clearTimeout(receiver.timer); receiver.reject(new Error('CDP closed')); }
      pending.clear();
    });
    await new Promise((resolve, reject) => {
      socket.addEventListener('open', resolve, { once: true });
      socket.addEventListener('error', reject, { once: true });
    });
    const send = (method, params) => new Promise((resolve, reject) => {
      const id = ++nextId;
      const timer = setTimeout(() => { pending.delete(id); reject(new Error(`CDP timeout: ${method}`)); }, 10000);
      pending.set(id, { resolve, reject, timer });
      socket.send(JSON.stringify({ id, method, params }));
    });
    const evaluateExpression = async expression => {
      const result = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
      if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails));
      return result.result.value;
    };
    return { url: () => target.url, evaluate: fn => evaluateExpression(`(${fn.toString()})()`), locator: selector => ({ waitFor: async () => {
      const deadline = Date.now() + 10000;
      while (Date.now() < deadline) {
        if (await evaluateExpression(`Boolean(document.querySelector(${JSON.stringify(selector)}))`)) return;
        await new Promise(resolve => setTimeout(resolve, 100));
      }
      throw new Error(`DOM readiness timeout: ${selector}`);
    } }) };
  }));
  return { contexts: () => [{ pages: () => pages }], close: async () => { for (const socket of sockets) socket.close(); } };
}
