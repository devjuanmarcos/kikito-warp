"""Browser pane parity. usage: browser_compare.py ref.png nat.png [--page-x 313] [--page-y 139]
       [--page-w W] [--page-h H] [--tol 10] [--gate 98] [--save diff.png]
Masks ONLY the web page rectangle (WebView2 content, outside the Kikito theme) and scores the rest.
Score = share of unmasked pixels whose every RGB channel differs by <= tol (same metric as compare.py).
Exit code 0 when TOTAL >= gate, 1 otherwise, 2 on bad input."""
import argparse
import sys

import numpy as np
from PIL import Image

RAIL_W, SIDEBAR_W = 64, 248
TOPBAR_H, GROUPS_H, TABS_H, ADDRESS_H = 34, 30, 34, 40

ap = argparse.ArgumentParser()
ap.add_argument('ref')
ap.add_argument('nat')
ap.add_argument('--page-x', type=int, default=RAIL_W + SIDEBAR_W + 1)
ap.add_argument('--page-y', type=int, default=TOPBAR_H + GROUPS_H + TABS_H + ADDRESS_H + 1)
ap.add_argument('--page-w', type=int, default=None, help='default: until the right edge')
ap.add_argument('--page-h', type=int, default=None, help='default: until the bottom edge')
ap.add_argument('--tol', type=int, default=10)
ap.add_argument('--gate', type=float, default=98.0)
ap.add_argument('--save', default=None, help='side-by-side ref | nat | diff x4 (masked area dimmed)')
args = ap.parse_args()


def load(path):
    im = Image.open(path).convert('RGBA')
    bg = Image.new('RGBA', im.size, (0, 0, 0, 255))
    return np.asarray(Image.alpha_composite(bg, im).convert('RGB')).astype(int)


ref, nat = load(args.ref), load(args.nat)
if ref.shape != nat.shape:
    print(f'ERRO: tamanhos diferentes  ref={ref.shape[1]}x{ref.shape[0]}  nat={nat.shape[1]}x{nat.shape[0]}')
    sys.exit(2)
h, w = ref.shape[:2]
px, py = args.page_x, args.page_y
pw = w - px if args.page_w is None else args.page_w
ph = h - py if args.page_h is None else args.page_h
if not (0 <= px < w and 0 <= py < h and pw > 0 and ph > 0):
    print(f'ERRO: retângulo da página fora da imagem ({px},{py},{pw},{ph}) em {w}x{h}')
    sys.exit(2)

keep = np.ones((h, w), bool)
keep[py:py + ph, px:px + pw] = False
diff = np.abs(ref - nat)
ok = (diff <= args.tol).all(axis=2)

# Regions follow the artboard layout; each one is scored only over its unmasked pixels.
chrome_y = TOPBAR_H
regions = {
    'rail': (0, 0, RAIL_W, h),
    'sidebar': (RAIL_W, 0, SIDEBAR_W, h),
    'topbar': (RAIL_W + SIDEBAR_W, 0, w - RAIL_W - SIDEBAR_W, TOPBAR_H),
    'grupos': (RAIL_W + SIDEBAR_W, chrome_y, w - RAIL_W - SIDEBAR_W, GROUPS_H),
    'abas': (RAIL_W + SIDEBAR_W, chrome_y + GROUPS_H, w - RAIL_W - SIDEBAR_W, TABS_H),
    'endereco': (RAIL_W + SIDEBAR_W, chrome_y + GROUPS_H + TABS_H, w - RAIL_W - SIDEBAR_W, py - chrome_y - GROUPS_H - TABS_H),
}
rows = []
for name, (x, y, rw, rh) in regions.items():
    if rw <= 0 or rh <= 0:
        continue
    k = keep[y:y + rh, x:x + rw]
    if not k.any():
        continue
    rows.append((name, ok[y:y + rh, x:x + rw][k].mean() * 100, diff[y:y + rh, x:x + rw][k].mean()))
total = ok[keep].mean() * 100
rows.append(('TOTAL', total, diff[keep].mean()))

print(f'mascara pagina = x{px} y{py} w{pw} h{ph}  ({(~keep).mean() * 100:.1f}% da imagem ignorado)  tol={args.tol}')
width = max(len(r[0]) for r in rows)
for n, s, m in rows:
    print(f'{n:<{width}}  {s:6.1f}%   mean|diff|={m:5.2f}')
print(f"{'GATE':<{width}}  {args.gate:6.1f}%   {'OK' if total >= args.gate else 'FALHOU'}")

if args.save:
    dim = np.where(keep[..., None], 1.0, 0.25)
    d = (diff * 4).clip(0, 255) * keep[..., None]
    side = np.concatenate([ref * dim, nat * dim, d], axis=1).clip(0, 255).astype('uint8')
    Image.fromarray(side).save(args.save)

sys.exit(0 if total >= args.gate else 1)
