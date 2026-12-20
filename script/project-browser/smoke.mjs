import assert from "node:assert/strict";
import { spawn, execFile } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createServer as createPortReservation } from "node:net";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const execFileAsync = promisify(execFile);
const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const composed = process.argv.slice(2).includes("--composed");
const binaryArguments = process.argv
  .slice(2)
  .filter((argument) => argument !== "--composed");
assert.ok(
  binaryArguments.length <= 1 &&
    !binaryArguments.some((argument) => argument.startsWith("--")),
  "expected optional binary path and --composed",
);
const binary = resolve(
  binaryArguments[0] ?? `${root}/target/debug/examples/project_browser.exe`,
);
const artifactsRoot = resolve(root, "target/project-browser-evidence");
await mkdir(artifactsRoot, { recursive: true });
const artifacts = await mkdtemp(`${artifactsRoot}/run-`);
const profile = resolve(artifacts, "profile");
const results = [];
const children = new Set();

const html = (path) => `<!doctype html><html lang="en"><meta charset="utf-8">
<title>Kikito browser probe ${path}</title><style>
body{font:18px system-ui;padding:28px;background:#18202d;color:#eee}button{padding:12px}
</style><h1>${path}</h1><p id="account"></p><button>Sign in to synthetic account</button>
<script>
function show(){document.querySelector('#account').textContent=document.cookie.includes('kikito_probe_session=synthetic')?'Signed in: probe account':'Signed out'}
document.querySelector('button').onclick=()=>{document.cookie='kikito_probe_session=synthetic; Path=/; Max-Age=3600; SameSite=Lax';localStorage.setItem('account','probe-account');show()};show();
</script></html>`;

const server = createServer((request, response) => {
  if (new URL(request.url, "http://localhost").pathname === "/native-control-slow") {
    response.writeHead(200, { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" });
    response.write("<!doctype html><title>Synthetic slow navigation</title><p>Pending response");
    return;
  }
  if (new URL(request.url, "http://localhost").pathname === "/redirect-a") {
    response.writeHead(302, { Location: "/project-a/next" });
    response.end();
    return;
  }
  response.writeHead(200, {
    "Content-Type": "text/html; charset=utf-8",
    "Cache-Control": "no-store",
  });
  response.end(html(new URL(request.url, "http://localhost").pathname));
});
server.listen(0, "127.0.0.1");
await once(server, "listening");
const origin = `http://127.0.0.1:${server.address().port}`;
const urls = [`${origin}/project-a`, `${origin}/project-b`];

async function pollUntil(check, description, timeout = 30000) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    if (await check()) return;
    await delay(100);
  }
  throw new Error(`Timed out: ${description}`);
}

async function freePort() {
  const reservation = createPortReservation();
  reservation.listen(0, "127.0.0.1");
  await once(reservation, "listening");
  const port = reservation.address().port;
  await new Promise((resolve, reject) =>
    reservation.close((error) => (error ? reject(error) : resolve())),
  );
  return port;
}

async function startProbe(phase, requestedUrls = urls) {
  const port = await freePort();
  const child = spawn(
    binary,
    [
      "--profile-dir",
      profile,
      "--cdp-port",
      String(port),
      "--navigation-events",
      "--navigation-controls",
      "--url",
      requestedUrls[0],
      "--url",
      requestedUrls[1],
      ...(composed ? ["--composed"] : []),
    ],
    { cwd: root, windowsHide: true, stdio: ["ignore", "pipe", "pipe"] },
  );
  children.add(child);
  let output = "";
  let launchError;
  child.stdout.on("data", (chunk) => {
    output += chunk;
  });
  child.stderr.on("data", (chunk) => {
    output += chunk;
  });
  child.on("error", (error) => {
    launchError = error;
  });
  child.on("exit", () => {
    children.delete(child);
  });
  try {
    await pollUntil(async () => {
      if (launchError) throw launchError;
      if (child.exitCode !== null)
        throw new Error(`Probe exited ${child.exitCode}: ${output}`);
      if (!output.includes("Browser probe ready:")) return false;
      try {
        const response = await fetch(`http://127.0.0.1:${port}/json/list`);
        const targets = await response.json();
        return requestedUrls.every((url) =>
          targets.some((target) => target.url === url),
        );
      } catch {
        return false;
      }
    }, `${phase}: native pages and CDP readiness`);
    return { child, port, requestedUrls, output: () => output };
  } catch (error) {
    await writeFile(resolve(artifacts, `${phase}.log`), output);
    throw error;
  }
}

async function stopProbe(probe, phase) {
  try {
    const processMatch = probe
      .output()
      .match(/Browser probe ready: \d+ pages; shared process (\d+)/);
    assert.ok(processMatch, "native browser process identity must be reported");
    const browserProcessId = Number(processMatch[1]);
    assert.ok(Number.isSafeInteger(browserProcessId) && browserProcessId > 0);
    const { stdout } = await execFileAsync(
      "powershell.exe",
      [
        "-NoProfile",
        "-Command",
        `$ErrorActionPreference = 'Stop'
$runtime = Get-Process -Id ${browserProcessId} -ErrorAction Stop
$null = $runtime.Handle
$hostProcess = Get-Process -Id ${probe.child.pid} -ErrorAction Stop
$timer = [System.Diagnostics.Stopwatch]::StartNew()
try {
  if (-not $hostProcess.CloseMainWindow()) { throw 'Probe has no closable window' }
  if (-not $runtime.WaitForExit(30000)) { throw 'Native browser process did not exit before profile restart' }
  [ordered]@{ browser_process_id = ${browserProcessId}; exited = $runtime.HasExited; elapsed_ms = $timer.ElapsedMilliseconds } | ConvertTo-Json -Compress
} finally {
  $runtime.Dispose()
  $hostProcess.Dispose()
}`,
      ],
      { windowsHide: true },
    );
    const runtimeExit = JSON.parse(stdout.trim());
    assert.equal(runtimeExit.browser_process_id, browserProcessId);
    assert.equal(runtimeExit.exited, true);
    await writeFile(
      resolve(artifacts, `${phase}-runtime-exit.json`),
      JSON.stringify(runtimeExit, null, 2),
    );
    await pollUntil(
      () => probe.child.exitCode !== null,
      `${phase}: graceful host shutdown`,
    );
    assert.equal(
      probe.child.exitCode,
      0,
      "native host must close successfully",
    );
    assert.ok(
      probe
        .output()
        .includes("Browser probe shutdown: native resources released"),
      "host must observe native resource release before exiting",
    );
    await pollUntil(async () => {
      try {
        await fetch(`http://127.0.0.1:${probe.port}/json/version`);
        return false;
      } catch {
        return true;
      }
    }, `${phase}: runtime shutdown`);
  } finally {
    await writeFile(resolve(artifacts, `${phase}.log`), probe.output());
  }
}

async function attach(probe) {
  const browser = await chromium.connectOverCDP(
    `http://127.0.0.1:${probe.port}`,
  );
  try {
    await pollUntil(() => {
      const pages = browser.contexts().flatMap((context) => context.pages());
      return probe.requestedUrls.every((url) =>
        pages.some((page) => page.url() === url),
      );
    }, "Playwright target attachment and page URL synchronization");
    const pages = browser.contexts().flatMap((context) => context.pages());
    const prefix = "Browser probe target: ";
    const nativeTargets = probe
      .output()
      .split(/\r?\n/)
      .filter((line) => line.startsWith(prefix))
      .map((line) => JSON.parse(line.slice(prefix.length)))
      .sort((left, right) => left.project_index - right.project_index);
    assert.equal(
      nativeTargets.length,
      2,
      "host must report both native target identities",
    );
    const controlsPrefix = "Browser probe controls: ";
    const nativeControls = probe.output().split(/\r?\n/)
      .filter((line) => line.startsWith(controlsPrefix))
      .map((line) => JSON.parse(line.slice(controlsPrefix.length)));
    assert.equal(nativeControls.length, 2, "both native pages must exercise navigation controls");
    for (const control of nativeControls) {
      assert.deepEqual(control.verified_actions, ["back", "forward", "reload", "stop"]);
      assert.ok(control.stopped_web_error > 0, "native stop must report cancellation");
      const target = nativeTargets.find((target) => target.project_index === control.project_index);
      assert.ok(target && target.target_id === control.target_id, "native controls must act on the bound target");
      assert.equal(control.restored_url, probe.requestedUrls[control.project_index - 1]);
    }
    assert.ok(
      nativeTargets.every(
        (target) =>
          target.commands_drained === true &&
          target.native_retirement_verified === true,
      ),
      "native identity verification commands must drain before readiness",
    );
    for (const field of ["target_id", "tab_id", "session_id"]) {
      assert.equal(
        new Set(nativeTargets.map((target) => target[field])).size,
        2,
        `native ${field} must be unique`,
      );
    }
    const externalTargets = await (
      await fetch(`http://127.0.0.1:${probe.port}/json/list`)
    ).json();
    for (const target of nativeTargets) {
      assert.ok(
        externalTargets.some((external) => external.id === target.target_id),
        "internal native target ID must match the debugging endpoint",
      );
      assert.equal(typeof target.retired_target_id, "string");
      assert.ok(
        !externalTargets.some(
          (external) => external.id === target.retired_target_id,
        ),
        "retired native controller must disappear from the debugging endpoint",
      );
    }
    const byTarget = new Map();
    for (const page of pages) {
      const session = await page.context().newCDPSession(page);
      try {
        const info = await session.send("Target.getTargetInfo");
        byTarget.set(info.targetInfo.targetId, page);
      } finally {
        await session.detach();
      }
    }
    const a = byTarget.get(nativeTargets[0].target_id);
    const b = byTarget.get(nativeTargets[1].target_id);
    assert.ok(a, "project A must be discoverable through Playwright");
    assert.ok(b, "project B must be discoverable through Playwright");
    await Promise.all([
      a.waitForLoadState("domcontentloaded"),
      b.waitForLoadState("domcontentloaded"),
    ]);
    assert.notEqual(
      a,
      b,
      "native target identities must resolve to distinct Playwright pages",
    );
    assert.equal(a.url(), probe.requestedUrls[0]);
    assert.equal(b.url(), probe.requestedUrls[1]);
    return { browser, a, b, nativeTargets };
  } catch (error) {
    await browser.close();
    throw error;
  }
}

try {
  const first = await startProbe("first-launch");
  const { browser, a, b } = await attach(first);
  results.push("native back, forward, reload and in-flight stop verified on both bound pages");
  try {
    await a
      .getByRole("button", { name: "Sign in to synthetic account" })
      .click();
    assert.equal(
      await a.locator("#account").textContent(),
      "Signed in: probe account",
    );
    await b.reload();
    assert.equal(
      await b.locator("#account").textContent(),
      "Signed in: probe account",
    );
    assert.equal(
      await b.evaluate(() => localStorage.getItem("account")),
      "probe-account",
    );
    results.push("cookie and localStorage shared across native pages");

    await a.goto(`${origin}/redirect-a`);
    assert.equal(b.url(), urls[1]);
    assert.equal(await b.getByRole("heading").textContent(), "/project-b");
    results.push("page navigation does not navigate the other page");
    const nativeEvents = () =>
      first
        .output()
        .split(/\r?\n/)
        .slice(0, -1)
        .filter((line) => line.startsWith("Browser probe navigation: "))
        .map((line) =>
          JSON.parse(line.slice("Browser probe navigation: ".length)),
        );
    await pollUntil(
      () =>
        nativeEvents().some(
          (event) =>
            event.project_index === 1 &&
            event.url === `${origin}/project-a/next` &&
            event.title === "Kikito browser probe /project-a/next" &&
            event.source_revision > 0 &&
            event.document_revision > 0 &&
            event.can_go_back === true &&
            event.navigation?.success === true &&
            event.navigation.loading === false,
        ),
      "native redirect/title/history/completion state",
    );
    await b.evaluate(() => {
      document.title = "Synthetic updated title";
    });
    await pollUntil(
      () =>
        nativeEvents().some(
          (event) =>
            event.project_index === 2 &&
            event.url === urls[1] &&
            event.title === "Synthetic updated title",
        ),
      "native dynamic title update",
    );
    await a.evaluate(() => {
      history.pushState({}, "", "/project-a/client-route");
    });
    await pollUntil(
      () =>
        nativeEvents().some(
          (event) =>
            event.project_index === 1 &&
            event.url === `${origin}/project-a/client-route` &&
            event.can_go_back === true,
        ),
      "native same-document navigation state",
    );
    await a.goBack();
    await pollUntil(
      () =>
        nativeEvents().some(
          (event) =>
            event.project_index === 1 &&
            event.url === `${origin}/project-a/next` &&
            event.can_go_forward === true,
        ),
      "native back navigation and forward availability",
    );
    const identities = first
      .output()
      .split(/\r?\n/)
      .filter((line) => line.startsWith("Browser probe target: "))
      .map((line) => JSON.parse(line.slice("Browser probe target: ".length)));
    assert.ok(
      nativeEvents().every(
        (event) =>
          !event.error &&
          identities.some(
            (identity) =>
              identity.project_index === event.project_index &&
              identity.target_id === event.target_id,
          ),
      ),
      "native navigation events must retain their real page identity and report no callback errors",
    );
    results.push(
      "native callbacks report redirect, title changes, same-document/back history and completion for the correct page",
    );

    await a.screenshot({ path: resolve(artifacts, "project-a.png") });
    await b.screenshot({ path: resolve(artifacts, "project-b.png") });
  } finally {
    await browser.close();
  }
  await stopProbe(first, "first-launch");

  const second = await startProbe("second-launch");
  const restored = await attach(second);
  try {
    assert.equal(
      await restored.a.locator("#account").textContent(),
      "Signed in: probe account",
    );
    assert.equal(
      await restored.b.locator("#account").textContent(),
      "Signed in: probe account",
    );
    assert.equal(
      await restored.b.evaluate(() => localStorage.getItem("account")),
      "probe-account",
    );
    results.push("shared authentication state survives graceful host restart");
    const cdp = await restored.a.context().newCDPSession(restored.a);
    assert.ok(
      (
        await cdp.send("Runtime.evaluate", {
          expression: "document.title",
          returnByValue: true,
        })
      ).result.value.includes("Kikito browser probe"),
    );
    await cdp.detach();
    results.push(
      "Playwright and direct CDP Runtime commands work on the embedded content",
    );
  } finally {
    await restored.browser.close();
  }
  await stopProbe(second, "second-launch");
  const collisionUrls = [`${origin}/same-document`, `${origin}/same-document`];
  const collision = await startProbe("identical-urls", collisionUrls);
  const identical = await attach(collision);
  try {
    await identical.a.evaluate(() => {
      document.body.dataset.projectIdentity = "first";
    });
    assert.equal(
      await identical.b.evaluate(() => document.body.dataset.projectIdentity),
      undefined,
      "equal URLs must not merge tab identities or DOM",
    );
    await identical.a.goto(`${origin}/same-document/next`);
    assert.equal(identical.b.url(), collisionUrls[1]);
    const session = await identical.a.context().newCDPSession(identical.a);
    try {
      assert.equal(
        (await session.send("Target.getTargetInfo")).targetInfo.targetId,
        identical.nativeTargets[0].target_id,
        "navigation must preserve the native target mapping",
      );
    } finally {
      await session.detach();
    }
    results.push(
      "native target IDs resolve distinct tabs with identical URLs and survive navigation",
    );
  } finally {
    await identical.browser.close();
  }
  await stopProbe(collision, "identical-urls");
  await writeFile(
    resolve(artifacts, "result.json"),
    JSON.stringify(
      {
        status: "passed",
        hosting: composed ? "composition" : "windowed",
        results,
      },
      null,
      2,
    ),
  );
  console.log(
    JSON.stringify(
      {
        status: "passed",
        hosting: composed ? "composition" : "windowed",
        results,
        artifacts,
      },
      null,
      2,
    ),
  );
} catch (error) {
  await writeFile(
    resolve(artifacts, "result.json"),
    JSON.stringify(
      {
        status: "failed",
        hosting: composed ? "composition" : "windowed",
        results,
        error: String(error),
        cause: String(error.cause ?? ""),
      },
      null,
      2,
    ),
  );
  console.error(error);
  process.exitCode = 1;
} finally {
  for (const child of children) child.kill();
  server.closeAllConnections();
  await new Promise((resolve) => server.close(resolve));
}
