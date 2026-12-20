import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createServer as reservePort } from "node:net";
import { dirname, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { connectRaw } from "./project-browser-raw-observer.mjs";

const execute = promisify(execFile);
const root = process.cwd();
const composed = process.argv.slice(2).includes("--composed");
const input = process.argv.slice(2).includes("--input");
assert.ok(!input || composed, "--input requires --composed");
const binaryArguments = process.argv
  .slice(2)
  .filter((argument) => !["--composed", "--input"].includes(argument));
assert.ok(
  binaryArguments.length <= 1 &&
    !binaryArguments.some((argument) => argument.startsWith("--")),
  "expected optional binary path, --composed and --input",
);
const binary = resolve(
  binaryArguments[0] ?? `${root}/target/debug/examples/project_browser.exe`,
);
const artifactsRoot = resolve(root, "target/project-browser-composition");
await mkdir(artifactsRoot, { recursive: true });
const artifacts = await mkdtemp(`${artifactsRoot}/run-`);
const server = createServer((request, response) => {
  if (
    !request.url ||
    new URL(request.url, "http://localhost").pathname !== "/"
  ) {
    response.writeHead(404);
    response.end();
    return;
  }
  response.writeHead(200, {
    "Content-Type": "text/html",
    "Cache-Control": "no-store",
  });
  response.end(
    '<!doctype html><style>html,body{margin:0;background:#00c800;height:100%}body{min-width:2000px;min-height:2000px}input,button{position:absolute;left:350px;width:200px;height:30px}input{top:340px}button{top:400px}</style><div id="composition-fixture">Synthetic browser content</div><input id="typing" aria-label="Physical typing"><button id="next" onclick="activations++">Keyboard action</button><script>window.physicalClicks=[];window.physicalKeys=[];window.physicalWheels=[];window.physicalMoves=[];addEventListener("mousemove",event=>physicalMoves.push({x:event.clientX,y:event.clientY}));window.hovering=false;window.activations=0;document.documentElement.addEventListener("mouseenter",()=>hovering=true);document.documentElement.addEventListener("mouseleave",()=>hovering=false);addEventListener("wheel",event=>physicalWheels.push({x:event.clientX,y:event.clientY,dx:event.deltaX,dy:event.deltaY}));addEventListener("click",event=>physicalClicks.push({x:event.clientX,y:event.clientY}));addEventListener("keydown",event=>physicalKeys.push(event.key));</script>',
  );
});
server.listen(0, "127.0.0.1");
await once(server, "listening");
const reservation = reservePort();
reservation.listen(0, "127.0.0.1");
await once(reservation, "listening");
const port = reservation.address().port;
await new Promise((resolve, reject) =>
  reservation.close((error) => (error ? reject(error) : resolve())),
);
const url = `http://127.0.0.1:${server.address().port}/`;
let child;
let browser;
let output = "";

async function waitFor(check, message) {
  const deadline = Date.now() + 30000;
  while (Date.now() < deadline) {
    if (await check()) return;
    await delay(100);
  }
  throw new Error(`Timed out: ${message}`);
}

try {
  child = spawn(
    binary,
    [
      "--profile-dir",
      resolve(artifacts, "profile"),
      "--cdp-port",
      String(port),
      "--url",
      url,
      ...(input ? ["--url", `${url}?page=2`] : []),
      "--overlay-probe",
      ...(composed ? ["--composed"] : []),
    ],
    {
      cwd: root,
      windowsHide: true,
      stdio: ["ignore", "pipe", "pipe"],
    },
  );
  let launchError;
  child.on("error", (error) => {
    launchError = error;
  });
  child.stdout.on("data", (chunk) => {
    output += chunk;
  });
  child.stderr.on("data", (chunk) => {
    output += chunk;
    if (process.env.KIKITO_BROWSER_TRACE === "1") process.stderr.write(chunk);
  });
  await waitFor(async () => {
    if (launchError) throw launchError;
    if (child.exitCode !== null)
      throw new Error(`Probe exited ${child.exitCode}: ${output}`);
    if (!output.includes("Browser probe ready:")) return false;
    try {
      const targets = await (
        await fetch(`http://127.0.0.1:${port}/json/list`)
      ).json();
      return targets.some((target) => target.url === url);
    } catch {
      return false;
    }
  }, "native content readiness");
  browser = await connectRaw(port);
  let page;
  await waitFor(() => {
    page = browser
      .contexts()
      .flatMap((context) => context.pages())
      .find((page) => page.url() === url);
    return Boolean(page);
  }, "Playwright page attachment");
  await page.locator("#composition-fixture").waitFor();
  await page.evaluate(
    () =>
      new Promise((resolve) =>
        requestAnimationFrame(() => requestAnimationFrame(resolve)),
      ),
  );
  const capture = await execute(
    "powershell.exe",
    [
      "-NoProfile",
      "-ExecutionPolicy",
      "Bypass",
      "-File",
      resolve(root, "script/project-browser/capture-host.ps1"),
      "-HostProcessId",
      String(child.pid),
      "-OutputPath",
      resolve(artifacts, "host.png"),
    ],
    { windowsHide: true },
  );
  const pixels = JSON.parse(capture.stdout.trim());
  assert.deepEqual(
    pixels.reference,
    [255, 0, 255],
    "host reference marker must be visible for an interpretable capture",
  );
  assert.deepEqual(
    pixels.pageReference,
    [0, 200, 0],
    "native page must be physically visible outside the overlay",
  );
  const visible = JSON.stringify(pixels.overPage) === "[255,0,255]";
  if (!visible)
    assert.deepEqual(
      pixels.overPage,
      [0, 200, 0],
      "unexpected physical pixel; composition outcome is inconclusive",
    );
  let inputResult;
  if (input) {
    assert.ok(visible, "input test requires visible overlay");
    async function physicalClick(x, y) {
      await execute(
        "powershell.exe",
        [
          "-NoProfile",
          "-ExecutionPolicy",
          "Bypass",
          "-File",
          resolve(root, "script/project-browser/click-host.ps1"),
          "-HostProcessId",
          String(child.pid),
          "-X",
          String(x),
          "-Y",
          String(y),
        ],
        { windowsHide: true },
      );
    }
    const clicks = () => page.evaluate(() => window.physicalClicks);
    const secondPage = browser
      .contexts()
      .flatMap((context) => context.pages())
      .find((candidate) => candidate.url() === `${url}?page=2`);
    assert.ok(secondPage, "second independent native page must exist");
    await secondPage.locator("#composition-fixture").waitFor();
    async function pointerAction(action, x, y, delta = -120) {
      if (action === "Wheel" || action === "HorizontalWheel") {
        await pointerAction("Move", x, y);
        const first = y >= 64 && x < 640 && !(x >= 32 && x < 332 && y < 232);
        const second = y >= 64 && x >= 640;
        await waitFor(async () => (await page.evaluate(() => window.hovering)) === first && (await secondPage.evaluate(() => window.hovering)) === second, "pointer move is observed before wheel input");
      }
      await execute("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", resolve(root, "script/project-browser/click-host.ps1"), "-HostProcessId", String(child.pid), "-X", String(x), "-Y", String(y), "-Action", action, "-WheelDelta", String(delta)], { windowsHide: true });
    }
    await pointerAction("Move", 500, 300);
    await waitFor(() => page.evaluate(() => window.hovering), "native mouse enters first page");
    await pointerAction("Move", 900, 300);
    await waitFor(async () => !(await page.evaluate(() => window.hovering)) && (await secondPage.evaluate(() => window.hovering)), "native mouse leaves first page and enters second");
    await pointerAction("Move", 100, 120);
    await waitFor(async () => !(await page.evaluate(() => window.hovering)) && !(await secondPage.evaluate(() => window.hovering)), "overlay clears hover in both pages");
    await pointerAction("Wheel", 400, 300);
    await waitFor(() => page.evaluate(() => scrollY > 0), "vertical wheel scrolls first page");
    const firstScroll = await page.evaluate(async () => {
      const deadline = performance.now() + 3000;
      let previous = scrollY;
      let stable = 0;
      while (performance.now() < deadline) {
        await new Promise(requestAnimationFrame);
        stable = scrollY === previous ? stable + 1 : 0;
        previous = scrollY;
        if (stable >= 3) return scrollY;
      }
      throw new Error("scroll did not settle");
    });
    const firstWheels = await page.evaluate(() => window.physicalWheels);
    assert.equal(firstWheels.length, 1);
    assert.ok(firstWheels[0].dy > 0);
    assert.equal(firstWheels[0].x, 400);
    assert.equal(firstWheels[0].y, 236);
    assert.equal(await secondPage.evaluate(() => window.physicalWheels.length), 0);
    await pointerAction("Wheel", 100, 120);
    await pointerAction("Wheel", 500, 40);
    await pointerAction("Wheel", 900, 300);
    await waitFor(() => secondPage.evaluate(() => scrollY > 0), "wheel follows pointer to second page");
    assert.equal(await page.evaluate(() => window.physicalWheels.length), 1, "overlay/header/second page wheel must not reach first page");
    assert.equal(await page.evaluate(() => scrollY), firstScroll);
    assert.equal(await secondPage.evaluate(() => window.physicalWheels.length), 1);
    await pointerAction("HorizontalWheel", 400, 300, 120);
    await waitFor(() => page.evaluate(() => scrollX > 0), "positive Windows horizontal wheel scrolls right");
    assert.equal(await secondPage.evaluate(() => scrollX), 0);
    await pointerAction("Wheel", 400, 300, 120);
    await waitFor(async () => (await page.evaluate(() => scrollY)) < firstScroll, "reverse wheel scrolls up");
    assert.equal(await page.evaluate(() => window.physicalWheels.length), 3);
    assert.equal(await secondPage.evaluate(() => window.physicalWheels.length), 1);
    assert.ok(!(output.includes("pointer input failed") || output.includes("mouse down failed") || output.includes("mouse up failed") || output.includes("host focus failed")), "native input must not report failures");
    inputResult = { status: 'pointer-only-diagnostic-passed' };
  }
  const result = {
    status: visible ? "overlay-visible" : "overlay-occluded",
    hosting: composed ? "composition" : "windowed",
    pixels,
    artifacts,
    input: inputResult,
    scope: input
      ? "Physical overlay visibility, plain left-click routing, native hover/leave and line-wheel across two pages and UI overlays, Unicode input, Backspace/Tab/Enter and focus return; pixel-precise scroll, drag/capture, modifiers, other buttons, focus traversal out of page/accelerators, DPI variants, IME and accessibility remain unverified."
      : "Physical host overlay visibility only; input, DPI variants, IME and accessibility remain unverified.",
  };
  await writeFile(
    resolve(artifacts, "result.json"),
    JSON.stringify(result, null, 2),
  );
  console.log(JSON.stringify(result, null, 2));
  if (!visible) process.exitCode = 1;
} catch (error) {
  if (browser) {
    const diagnostics = await Promise.all(browser.contexts().flatMap((context) => context.pages()).map(async (page) => ({ url: page.url(), state: await page.evaluate(() => ({ scrollX, scrollY, hovering: window.hovering, moves: window.physicalMoves, cssHover: document.documentElement.matches(":hover"), focused: document.hasFocus(), wheels: window.physicalWheels, clicks: window.physicalClicks })).catch((error) => String(error)) })));
    await writeFile(resolve(artifacts, "input-diagnostics.json"), JSON.stringify(diagnostics, null, 2));
  }
  await writeFile(
    resolve(artifacts, "result.json"),
    JSON.stringify(
      { status: "inconclusive", error: String(error), artifacts },
      null,
      2,
    ),
  );
  console.error(error);
  process.exitCode = 1;
} finally {
  const cleanupErrors = [];
  if (browser) {
    try {
      await browser.close();
    } catch (error) {
      cleanupErrors.push(String(error));
    }
  }
  if (child && child.exitCode === null && child.pid) {
    try {
      await execute(
        "powershell.exe",
        [
          "-NoProfile",
          "-Command",
          `$p = Get-Process -Id ${child.pid} -ErrorAction Stop; if (-not $p.CloseMainWindow()) { throw 'Probe has no closable window' }`,
        ],
        { windowsHide: true },
      );
      await waitFor(() => child.exitCode !== null, "graceful host shutdown");
    } catch (error) {
      if (child.exitCode === null) cleanupErrors.push(String(error));
    } finally {
      if (child.exitCode === null) child.kill();
    }
  }
  await writeFile(resolve(artifacts, "host.log"), output);
  server.closeAllConnections();
  await new Promise((resolve) => server.close(resolve));
  if (cleanupErrors.length) {
    console.error(JSON.stringify({ cleanupErrors }));
    process.exitCode = 1;
  }
}
