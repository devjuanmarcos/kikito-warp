// Referência da pane de navegador (artboard Navegador-Manual.dc.html, 1280x800).
// uso: node ref_browser.mjs <out_dir> [--dir <pasta dos artboards>] [--fallback <pasta>] [--port 8767]
//                           [--artboard Navegador-Manual.dc.html] [--name browser_ref.png]
// Serve a pasta dos artboards por HTTP (arquivos ausentes em --dir, como support.js e kikito.css, saem de
// --fallback) e captura a viewport via CDP. O runtime (support.js) baixa React de cdn.jsdelivr.net e o artboard
// usa Roboto do Google Fonts: é preciso rede.
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { launchChrome } from './cdp.mjs';

const SCRATCH = 'C:/Users/Marcos/AppData/Local/Temp/claude/8b222c64c99cdf41/6c859c10-deab-4695-a931-d87f93a73a2e/scratchpad';
const args = process.argv.slice(2);
const opt = (name, def) => { const i = args.indexOf('--' + name); return i >= 0 ? args[i + 1] : def; };
const out = args[0];
if (!out || out.startsWith('--')) { console.error('uso: node ref_browser.mjs <out_dir> [--dir ...] [--fallback ...] [--port N]'); process.exit(2); }
const artboard = opt('artboard', 'Navegador-Manual.dc.html');
const fallback = opt('fallback', SCRATCH + '/kt/project');
const live = SCRATCH + '/live/project';
const dir = opt('dir', fs.existsSync(path.join(live, artboard)) ? live : fallback);
const port = Number(opt('port', '8767'));
const name = opt('name', 'browser_ref.png');
const W = 1280, H = 800;

const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8', '.json': 'application/json; charset=utf-8', '.png': 'image/png', '.svg': 'image/svg+xml', '.woff2': 'font/woff2' };
const resolveFile = (rel) => {
  for (const root of [dir, fallback]) {
    const base = path.resolve(root);
    const file = path.resolve(base, rel);
    if (file.startsWith(base + path.sep) && fs.existsSync(file) && fs.statSync(file).isFile()) return file;
  }
  return null;
};
for (const need of [artboard, 'support.js']) {
  if (!resolveFile(need)) { console.error(`ABORT: ${need} não encontrado em ${dir} nem em ${fallback}`); process.exit(1); }
}
const server = http.createServer((req, res) => {
  const rel = decodeURIComponent(new URL(req.url, 'http://x').pathname).replace(/^\/+/, '');
  const file = resolveFile(rel);
  if (!file) { res.writeHead(404); res.end('not found'); return; }
  res.writeHead(200, { 'Content-Type': TYPES[path.extname(file).toLowerCase()] ?? 'application/octet-stream', 'Cache-Control': 'no-store' });
  fs.createReadStream(file).pipe(res);
});
await new Promise((ok, fail) => { server.once('error', fail); server.listen(port, '127.0.0.1', ok); });

fs.mkdirSync(out, { recursive: true });
const c = await launchChrome({ port: 9334, profileDir: out + '/chrome-profile', width: W, height: H });
let code = 0;
try {
  await c.navigate(`http://127.0.0.1:${port}/${encodeURIComponent(artboard)}`);
  // O runtime monta o conteúdo de <x-dc> de forma assíncrona: espera o quadro .kt com o tamanho final.
  const probe = `(()=>{const find=(root,sel)=>{const e=root.querySelector(sel);if(e)return e;for(const n of root.querySelectorAll('*')){if(n.shadowRoot){const r=find(n.shadowRoot,sel);if(r)return r;}}return null;};
    const kt=find(document,'.kt');if(!kt)return null;const r=kt.getBoundingClientRect();const p=find(document,'.page');const pr=p?p.getBoundingClientRect():null;
    return JSON.stringify({kt:[r.x,r.y,r.width,r.height],page:pr?[pr.x,pr.y,pr.width,pr.height]:null});})()`;
  let rects = null;
  for (let i = 0; i < 60; i++) {
    const v = await c.evaluate(probe);
    if (v) { rects = JSON.parse(v); if (rects.kt[2] === W && rects.kt[3] === H) break; }
    await new Promise(r => setTimeout(r, 500));
  }
  if (!rects || rects.kt[2] !== W || rects.kt[3] !== H) { console.error(`AVISO: quadro .kt ${W}x${H} não detectado (rects=${JSON.stringify(rects)}); capturando assim mesmo`); code = 1; }
  await c.evaluate('document.fonts.ready.then(()=>true)');
  await c.move(900, 700);
  await new Promise(r => setTimeout(r, 600));
  await c.shot(`${out}/${name}`, { x: 0, y: 0, width: W, height: H });
  console.log(`ref ${W} x ${H} -> ${out}/${name}  (origem: ${dir})`);
  // Retângulo real da página web no artboard: use como --page-x/--page-y no browser_compare.py.
  if (rects?.page) console.log(`page rect = x${rects.page[0]} y${rects.page[1]} w${rects.page[2]} h${rects.page[3]}`);
} finally {
  c.close();
  server.close();
}
process.exit(code);
