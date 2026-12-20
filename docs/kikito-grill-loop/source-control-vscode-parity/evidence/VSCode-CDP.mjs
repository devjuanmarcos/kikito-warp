import { writeFile } from 'node:fs/promises';

const targets = await fetch('http://127.0.0.1:9335/json/list').then(response => response.json());
const target = targets.find(item => item.type === 'page' && (item.title.includes('git-parity-reference-fixture') || item.id === 'BB5D56EBB9586B647E1779ED51F368C4'));
if (!target || !target.url.startsWith('vscode-file://')) throw new Error('Owned VS Code fixture target missing');
const socket = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
    socket.addEventListener('open', resolve, { once: true });
    socket.addEventListener('error', reject, { once: true });
});
let sequence = 0;
const pending = new Map();
socket.addEventListener('message', event => {
    const message = JSON.parse(event.data);
    const request = pending.get(message.id);
    if (!request) return;
    pending.delete(message.id);
    clearTimeout(request.timer);
    if (message.error) request.reject(new Error(JSON.stringify(message.error)));
    else request.resolve(message.result);
});
function send(method, params = {}) {
    return new Promise((resolve, reject) => {
        const id = ++sequence;
        const timer = setTimeout(() => {
            pending.delete(id);
            reject(new Error(`CDP timeout: ${method}`));
        }, 15000);
        pending.set(id, { resolve, reject, timer });
        socket.send(JSON.stringify({ id, method, params }));
    });
}
async function evaluate(expression) {
    const response = await send('Runtime.evaluate', { expression, returnByValue: true });
    if (response.exceptionDetails) throw new Error(JSON.stringify(response.exceptionDetails));
    return response.result.value;
}
try {
    const command = process.argv[2] || 'snapshot';
    if (command === 'snapshot') {
        const result = await evaluate(`Array.from(document.querySelectorAll('.monaco-list-row, [role="tab"], [role="menuitem"], [role="tree"], [role="dialog"]')).map(element => {
            const rect = element.getBoundingClientRect();
            return { role: element.getAttribute('role'), label: element.getAttribute('aria-label'), text: element.textContent.slice(0, 500), classes: element.className, rect: { x: rect.x, y: rect.y, width: rect.width, height: rect.height } };
        }).filter(item => item.rect.width > 0 && item.rect.height > 0)`);
        console.log(JSON.stringify(result, null, 2));
    } else if (command === 'open-scm') {
        const point = await evaluate(`(() => {
            const element = Array.from(document.querySelectorAll('[role="tab"]')).find(element => element.getAttribute('aria-label')?.startsWith('Source Control'));
            if (!element) throw new Error('Source Control tab missing');
            const rect = element.getBoundingClientRect();
            return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
        })()`);
        await send('Input.dispatchMouseEvent', { type: 'mousePressed', button: 'left', buttons: 1, clickCount: 1, ...point });
        await send('Input.dispatchMouseEvent', { type: 'mouseReleased', button: 'left', buttons: 0, clickCount: 1, ...point });
        console.log(JSON.stringify({ action: command, point }));
    } else if (command === 'dismiss-menu') {
        await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
        await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
        console.log(JSON.stringify({ action: command }));
    } else if (command === 'hover-menu-submenu') {
        const label = process.argv[3];
        if (!['GitLens', 'Commit', 'Changes', 'Pull, Push', 'Branch', 'Remote', 'Stash', 'Tags', 'File History', 'Open Changes with', 'Share'].includes(label)) throw new Error('Unsupported reference submenu');
        const point = await evaluate(`(() => {
            const label=${JSON.stringify(label)};
            const element=Array.from(document.querySelectorAll('[role="menuitem"]')).find(element=>element.querySelector('.action-label')?.textContent.trim()===label && element.hasAttribute('aria-haspopup'));
            if(!element) throw new Error('Visible reference submenu missing');
            const rect=element.getBoundingClientRect();
            return {x:rect.x+rect.width/2,y:rect.y+rect.height/2};
        })()`);
        await send('Input.dispatchMouseEvent',{type:'mouseMoved',buttons:0,...point});
        console.log(JSON.stringify({action:command,label,point}));
    } else if (command === 'open-repository-menu') {
        const point = await evaluate(`(() => {
            const row=Array.from(document.querySelectorAll('.scm-view .monaco-list-row')).find(element=>element.getAttribute('aria-label')==='git-parity-reference-fixture Git');
            const element=row?.querySelector('.codicon-toolbar-more');
            if(!element) throw new Error('Owned repository More Actions missing');
            const rect=element.getBoundingClientRect();
            return {x:rect.x+rect.width/2,y:rect.y+rect.height/2};
        })()`);
        await send('Input.dispatchMouseEvent',{type:'mousePressed',button:'left',buttons:1,clickCount:1,...point});
        await send('Input.dispatchMouseEvent',{type:'mouseReleased',button:'left',buttons:0,clickCount:1,...point});
        console.log(JSON.stringify({action:command,point}));
    } else if (command === 'open-commit-menu') {
        const point = await evaluate(`(() => {
            const element=document.querySelector('.scm-view .monaco-dropdown-button');
            if(!element) throw new Error('Commit dropdown missing');
            const rect=element.getBoundingClientRect();
            return {x:rect.x+rect.width/2,y:rect.y+rect.height/2};
        })()`);
        await send('Input.dispatchMouseEvent',{type:'mousePressed',button:'left',buttons:1,clickCount:1,...point});
        await send('Input.dispatchMouseEvent',{type:'mouseReleased',button:'left',buttons:0,clickCount:1,...point});
        console.log(JSON.stringify({action:command,point}));
    } else if (command === 'open-history-picker') {
        const point = await evaluate(`(() => {
            const element=document.querySelector('.scm-graph-history-item-picker');
            if(!element) throw new Error('Graph history picker missing');
            const rect=element.getBoundingClientRect();
            return {x:rect.x+rect.width/2,y:rect.y+rect.height/2};
        })()`);
        await send('Input.dispatchMouseEvent',{type:'mousePressed',button:'left',buttons:1,clickCount:1,...point});
        await send('Input.dispatchMouseEvent',{type:'mouseReleased',button:'left',buttons:0,clickCount:1,...point});
        console.log(JSON.stringify({action:command,point}));
    } else if (command === 'request-discard-all') {
        const point = await evaluate(`(() => {
            const element = document.querySelector('.scm-view [aria-label="Discard All Changes"]');
            if (!element) throw new Error('Discard All Changes missing');
            const rect = element.getBoundingClientRect();
            return {x:rect.x+rect.width/2,y:rect.y+rect.height/2};
        })()`);
        await send('Input.dispatchMouseEvent', {type:'mousePressed',button:'left',buttons:1,clickCount:1,...point});
        await send('Input.dispatchMouseEvent', {type:'mouseReleased',button:'left',buttons:0,clickCount:1,...point});
        console.log(JSON.stringify({action:command,point}));
    } else if (command === 'open-commit-changes') {
        const point = await evaluate(`(() => {
            const element=Array.from(document.querySelectorAll('.context-view [role="menuitem"]')).find(element=>element.textContent.trim()==='Open Changes');
            if(!element) throw new Error('Open Changes menu item missing');
            const rect=element.getBoundingClientRect();return {x:rect.x+rect.width/2,y:rect.y+rect.height/2};
        })()`);
        await send('Input.dispatchMouseEvent',{type:'mousePressed',button:'left',buttons:1,clickCount:1,...point});
        await send('Input.dispatchMouseEvent',{type:'mouseReleased',button:'left',buttons:0,clickCount:1,...point});
        console.log(JSON.stringify({action:command,point}));
    } else if (command === 'request-discard') {
        const point = await evaluate(`(() => {
            const element = Array.from(document.querySelectorAll('.context-view [role="menuitem"]')).find(element => element.textContent.trim() === 'Discard Changes');
            if (!element) throw new Error('Discard menu item missing');
            const rect = element.getBoundingClientRect();
            return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
        })()`);
        await send('Input.dispatchMouseEvent', { type: 'mousePressed', button: 'left', buttons: 1, clickCount: 1, ...point });
        await send('Input.dispatchMouseEvent', { type: 'mouseReleased', button: 'left', buttons: 0, clickCount: 1, ...point });
        console.log(JSON.stringify({ action: command, point }));
    } else if (command === 'context-worktree' || command === 'context-repository') {
        const name = command === 'context-worktree' ? 'git-parity-worktree Git' : 'git-parity-reference-fixture Git';
        const point = await evaluate(`(() => {
            const element = Array.from(document.querySelectorAll('.scm-view .monaco-list-row')).find(element => element.getAttribute('aria-label') === ${JSON.stringify(name)});
            if (!element) throw new Error('Owned repository row missing');
            const rect=element.getBoundingClientRect();
            return {x:rect.x+80,y:rect.y+rect.height/2};
        })()`);
        await send('Input.dispatchMouseEvent', {type:'mousePressed',button:'right',buttons:2,clickCount:1,...point});
        await send('Input.dispatchMouseEvent', {type:'mouseReleased',button:'right',buttons:0,clickCount:1,...point});
        console.log(JSON.stringify({action:command,point}));
    } else if (command === 'context-current-commit' || command === 'context-commit' || command === 'context-file' || command === 'open-file-changes' || command === 'context-untracked' || command === 'hover-commit') {
        const matcher = command === 'context-untracked'
            ? "element.getAttribute('aria-label') === 'new.txt, Untracked'"
            : command === 'context-current-commit'
            ? "element.textContent.includes('feat: second fixture')"
            : command !== 'context-file' && command !== 'open-file-changes'
            ? "element.textContent.includes('feat: initial fixture')"
            : "element.getAttribute('aria-label') === 'tracked.txt, Modified'";
        const point = await evaluate(`(() => {
            const element = Array.from(document.querySelectorAll('.monaco-list-row')).filter(element => ${matcher}).at(-1);
            if (!element) throw new Error('Fixture row missing');
            const rect = element.getBoundingClientRect();
            return { x: rect.x + Math.min(70, rect.width / 2), y: rect.y + rect.height / 2 };
        })()`);
        if (command === 'hover-commit') {
            await send('Input.dispatchMouseEvent', { type: 'mouseMoved', button: 'none', buttons: 0, ...point });
        } else if (command === 'open-file-changes') {
            await send('Input.dispatchMouseEvent', { type: 'mousePressed', button: 'left', buttons: 1, clickCount: 1, ...point });
            await send('Input.dispatchMouseEvent', { type: 'mouseReleased', button: 'left', buttons: 0, clickCount: 1, ...point });
        } else {
            await send('Input.dispatchMouseEvent', { type: 'mousePressed', button: 'right', buttons: 2, clickCount: 1, ...point });
            await send('Input.dispatchMouseEvent', { type: 'mouseReleased', button: 'right', buttons: 0, clickCount: 1, ...point });
        }
        console.log(JSON.stringify({ action: command, point }));
    } else if (command === 'resize-graph') {
        const point = await evaluate(`(() => {
            const element=Array.from(document.querySelectorAll('.monaco-sash.horizontal')).find(element=>{
                const rect=element.getBoundingClientRect();
                return !element.classList.contains('disabled') && rect.x<100 && rect.y>150 && rect.y<800;
            });
            if(!element) throw new Error('SCM graph divider missing');
            const rect=element.getBoundingClientRect();
            return {x:rect.x+rect.width/2,y:rect.y+rect.height/2};
        })()`);
        await send('Input.dispatchMouseEvent',{type:'mouseMoved',button:'none',buttons:0,...point});
        await send('Input.dispatchMouseEvent',{type:'mousePressed',button:'left',buttons:1,clickCount:1,...point});
        await send('Input.dispatchMouseEvent',{type:'mouseMoved',button:'left',buttons:1,x:point.x,y:point.y-90});
        await send('Input.dispatchMouseEvent',{type:'mouseReleased',button:'left',buttons:0,clickCount:1,x:point.x,y:point.y-90});
        console.log(JSON.stringify({action:command,from:point,to:{x:point.x,y:point.y-90}}));
    } else if (command === 'inspect-actions') {
        console.log(JSON.stringify(await evaluate(`Array.from(document.querySelectorAll('.scm-view [aria-label], .scm-view [title], .scm-history-view [aria-label], .scm-history-view [title], .pane-header [aria-label], .monaco-sash')).map(element => {
            const rect = element.getBoundingClientRect();
            return { label: element.getAttribute('aria-label'), title: element.getAttribute('title'), classes: element.className, text: element.textContent.slice(0,100), rect: { x:rect.x, y:rect.y, width:rect.width, height:rect.height } };
        }).filter(item => item.rect.width > 0 && item.rect.height > 0)`), null, 2));
    } else if (command === 'hover-changes') {
        const point = await evaluate(`(() => {
            const element = Array.from(document.querySelectorAll('.scm-view .monaco-list-row')).find(element => element.getAttribute('aria-label') === 'Changes');
            if (!element) throw new Error('Changes group missing');
            const rect = element.getBoundingClientRect();
            return {x:rect.x+rect.width-60,y:rect.y+rect.height/2};
        })()`);
        await send('Input.dispatchMouseEvent', {type:'mouseMoved',button:'none',buttons:0,...point});
        console.log(JSON.stringify({action:command,point}));
    } else if (command === 'measure-hover') {
        const result = await evaluate(`Array.from(document.querySelectorAll('.monaco-hover, .monaco-hover *, .scm-history-view [class*="label"], .scm-history-view [class*="badge"]')).map(element=>{
            const style=getComputedStyle(element), rect=element.getBoundingClientRect();
            return {text:element.textContent.slice(0,300),classes:element.className,rect:{x:rect.x,y:rect.y,width:rect.width,height:rect.height},font:style.font,color:style.color,background:style.backgroundColor,border:style.border,padding:style.padding};
        }).filter(element=>element.rect.width>0&&element.rect.height>0)`);
        console.log(JSON.stringify(result,null,2));
    } else if (command === 'measure') {
        const result = await evaluate(`({
            devicePixelRatio: window.devicePixelRatio,
            viewport: { width: innerWidth, height: innerHeight },
            elements: Array.from(document.querySelectorAll('.context-view [role="menuitem"], .context-view .monaco-menu, .scm-view .monaco-list-row, .scm-history-view .monaco-list-row')).map(element => {
                const style = getComputedStyle(element);
                const rect = element.getBoundingClientRect();
                return { text: element.textContent, classes: element.className, disabled: element.getAttribute('aria-disabled'), width: rect.width, height: rect.height, font: style.font, background: style.backgroundColor, color: style.color, padding: style.padding, border: style.border, lineHeight: style.lineHeight };
            })
        })`);
        console.log(JSON.stringify(result, null, 2));
    } else if (command === 'screenshot') {
        const result = await send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
        const path = new URL('./vscode-cdp-current.png', import.meta.url);
        await writeFile(path, Buffer.from(result.data, 'base64'));
        console.log(path.pathname);
    } else {
        throw new Error(`Unsupported fixture action: ${command}`);
    }
} finally {
    socket.close();
}
