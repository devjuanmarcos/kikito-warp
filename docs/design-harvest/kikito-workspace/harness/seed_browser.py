"""Seed do cenário do artboard Navegador-Manual.dc.html no perfil de dados `parity`.

uso: python seed_browser.py [--profile parity] [--db <warp.sqlite>] [--repos <pasta>] [--mkdirs] [--dry-run]

Grava a organização "parity", os projetos "fixture" (selecionado) e "admin-panel" e, em
`project_browser_state`, um snapshot com a sessão manual do projeto "fixture" e três abas.
Idempotente: IDs e UUIDs são fixos e todo o estado anterior do workspace local e do navegador é
substituído. Rode com o app FECHADO: o coordenador do navegador mantém o modelo em memória e
regrava o snapshot inteiro na próxima alteração.
"""
import argparse, json, os, sqlite3, sys, time, uuid

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument('--profile', default='parity', help='WARP_DATA_PROFILE usado pelo native_browser.ps1')
ap.add_argument('--db', help=r'padrão: %%LOCALAPPDATA%%\warp\WarpOss-<profile>\data\warp.sqlite')
ap.add_argument('--repos', help=r'pasta-mãe dos projetos; padrão: %%LOCALAPPDATA%%\Temp\kikito-parity\repos')
ap.add_argument('--mkdirs', action='store_true', help='cria as pastas dos projetos (vazias, sem git)')
ap.add_argument('--dry-run', action='store_true', help='imprime o snapshot e não grava nada')
args = ap.parse_args()
if hasattr(sys.stdout, 'reconfigure'):
    sys.stdout.reconfigure(encoding='utf-8')

local = os.environ.get('LOCALAPPDATA') or os.path.expanduser(r'~\AppData\Local')
db = args.db or os.path.join(local, 'warp', f'WarpOss-{args.profile}', 'data', 'warp.sqlite')
R = os.path.abspath(args.repos or os.path.join(local, 'Temp', 'kikito-parity', 'repos'))

ORG_ID, FIXTURE_ID, ADMIN_ID = 1, 1, 2
orgs = [(ORG_ID, 'parity', 0, 'yellow')]
now = int(time.time() * 1000)
projects = [
    (FIXTURE_ID, ORG_ID, 'fixture', os.path.join(R, 'fixture'), 0, now - 4 * 60000),
    (ADMIN_ID, ORG_ID, 'admin-panel', os.path.join(R, 'admin-panel'), 1, now - 55 * 60000),
]

# UUIDs v4 fixos (nibble de versão 4, variante 8) para o seed ser reprodutível.
SESSION = '5e55104b-0000-4000-8000-000000000001'
tabs = [
    ('7ab00000-0000-4000-8000-000000000001', 'http://localhost:3000/painel', 'Painel'),
    ('7ab00000-0000-4000-8000-000000000002', 'http://localhost:3000/docs', 'Docs da API'),
    ('7ab00000-0000-4000-8000-000000000003', 'http://localhost:3000/login', 'Entrar · provedor'),
]
# Formato serde de project_browser::BrowserSnapshot (crates/project_browser/src/lib.rs): ProjectId,
# BrowserSessionId e BrowserTabId são #[serde(transparent)] (número e strings UUID); Url é string.
snapshot = {
    'version': 1,
    'sessions': [{
        'id': SESSION,
        'owner': {'project_id': FIXTURE_ID, 'terminal_session_id': None},
        'tabs': [{'id': i, 'url': u, 'title': t, 'pinned': False, 'zoom': 1.0} for i, u, t in tabs],
        'selected_tab': tabs[0][0],
    }],
}

# Mesmas regras de BrowserModel::restore, para falhar aqui e não na restauração do app.
ids = [SESSION] + [t[0] for t in tabs]
assert len(set(ids)) == len(ids), 'IDs duplicados'
for i in ids:
    assert uuid.UUID(i).version == 4 and str(uuid.UUID(i)) == i, f'UUID v4 inválido: {i}'
for s in snapshot['sessions']:
    assert s['owner']['project_id'] > 0
    assert s['selected_tab'] is None or s['selected_tab'] in [t['id'] for t in s['tabs']]
    for t in s['tabs']:
        assert t['url'].startswith(('http://', 'https://')) or t['url'] == 'about:blank', t['url']
        assert 0.25 <= t['zoom'] <= 5
encoded = json.dumps(snapshot, ensure_ascii=False, separators=(',', ':'))

if args.dry_run:
    print(db)
    print(encoded)
    sys.exit(0)
if not os.path.isfile(db):
    sys.exit(f'ABORT: banco não encontrado: {db} (abra o app uma vez com WARP_DATA_PROFILE={args.profile})')
if args.mkdirs:
    for p in projects:
        os.makedirs(p[3], exist_ok=True)

c = sqlite3.connect(db, timeout=10)
have = {r[0] for r in c.execute("SELECT name FROM sqlite_master WHERE type='table'")}
need = {'local_workspace_organizations', 'local_workspace_projects', 'local_workspace_project_tabs',
        'local_workspace_state', 'project_browser_state'}
if need - have:
    # Criar a tabela aqui quebraria a migration embutida (2026-11-30-000000_create_project_browser).
    sys.exit(f'ABORT: tabelas ausentes {sorted(need - have)}; abra o app atual uma vez para rodar as migrations')

c.execute('PRAGMA foreign_keys=OFF')
for t in ('local_workspace_project_tabs', 'local_workspace_projects', 'local_workspace_organizations'):
    c.execute(f'DELETE FROM {t}')
for i, n, o, col in orgs:
    c.execute('INSERT INTO local_workspace_organizations (id,name,sort_order,accent_color,image_data) VALUES (?,?,?,?,NULL)', (i, n, o, col))
for i, o, n, p, s, ts in projects:
    # path_key como em normalize_path_key: caminho absoluto de unidade, sem barra final, minúsculo.
    c.execute('INSERT INTO local_workspace_projects (id,organization_id,name,path,path_key,sort_order,last_opened_ts) VALUES (?,?,?,?,?,?,?)', (i, o, n, p, p.lower(), s, ts))
c.execute('INSERT INTO local_workspace_state (id,selected_organization_id,selected_project_id) VALUES (1,?,?) '
          'ON CONFLICT(id) DO UPDATE SET selected_organization_id=excluded.selected_organization_id, '
          'selected_project_id=excluded.selected_project_id', (ORG_ID, FIXTURE_ID))
# O projeto dono da sessão precisa existir em local_workspace_projects: save_for_projects recusa
# o snapshot inteiro (MissingProject) se alguma sessão apontar para um projeto ausente.
c.execute('INSERT INTO project_browser_state (id, snapshot) VALUES (1, ?) '
          'ON CONFLICT(id) DO UPDATE SET snapshot = excluded.snapshot', (encoded,))
c.commit()
print(c.execute('select count(*) from local_workspace_projects').fetchone())
print(c.execute('select snapshot from project_browser_state where id=1').fetchone()[0])
