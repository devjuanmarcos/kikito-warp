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
import { chromium } from "playwright-core";
import { classifyProbeFailure } from "./diagnostics.mjs";

const execute = promisify(execFile);
const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const composed = process.argv.slice(2).includes("--composed");
const pointerOnly = process.argv.slice(2).includes("--pointer-only");
const nativeClip = process.argv.slice(2).includes("--native-clip");
const input = process.argv.slice(2).includes("--input") || pointerOnly;
assert.ok(!input || composed, "input checks require --composed");
assert.ok(
  !nativeClip || (composed && !input),
  "native clip check requires --composed without input checks",
);
const binaryArguments = process.argv
  .slice(2)
  .filter(
    (argument) =>
      !["--composed", "--input", "--pointer-only", "--native-clip"].includes(
        argument,
      ),
  );
assert.ok(
  binaryArguments.length <= 1 &&
    !binaryArguments.some((argument) => argument.startsWith("--")),
  "expected optional binary path, --composed, --input, --pointer-only and --native-clip",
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
    '<!doctype html><style>html,body{margin:0;background:#00c800;height:100%}body{min-width:2000px;min-height:2000px}input,button{position:absolute;left:350px;width:200px;height:30px}input{top:340px}button{top:400px}</style><div id="composition-fixture">Synthetic browser content</div><input id="typing" aria-label="Physical typing"><button id="next" onclick="activations++">Keyboard action</button><script>window.physicalClicks=[];window.physicalKeys=[];window.physicalWheels=[];window.physicalMoves=[];addEventListener("mousemove",event=>physicalMoves.push({x:event.clientX,y:event.clientY}));window.hovering=false;window.activations=0;document.documentElement.addEventListener("mouseenter",()=>hovering=true);document.documentElement.addEventListener("mouseleave",()=>hovering=false);addEventListener("wheel",event=>physicalWheels.push({x:event.clientX,y:event.clientY,dx:event.deltaX,dy:event.deltaY}));addEventListener("click",event=>physicalClicks.push({x:event.clientX,y:event.clientY}));addEventListener("keydown",event=>physicalKeys.push(event.key));</script>'.replace(
      "#00c800",
      new URL(request.url, "http://localhost").searchParams.get("underlay") ===
        "1"
        ? "#0000ff"
        : "#00c800",
    ),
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
let phase = "startup";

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
      ...(nativeClip ? [`${url}?underlay=1`, "--url", url] : [url]),
      ...(input ? ["--url", `${url}?page=2`] : []),
      "--overlay-probe",
      ...(composed ? ["--composed"] : []),
      ...(nativeClip ? ["--native-clip"] : []),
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
  browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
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
  phase = "physical-capture";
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
  let nativeClipViewport;
  if (nativeClip) {
    nativeClipViewport = await page.evaluate(() => ({
      width: innerWidth,
      height: innerHeight,
    }));
    assert.equal(
      nativeClipViewport.width,
      pixels.width / pixels.scale,
      "clip must not shrink the native page viewport",
    );
    assert.equal(
      nativeClipViewport.height,
      pixels.height / pixels.scale - 64,
      "clip must preserve native page height",
    );
    for (const sample of [pixels.rightReference, pixels.bottomReference]) {
      assert.ok(
        sample[0] <= 2 &&
          sample[1] <= 2 &&
          sample[2] >= 126 &&
          sample[2] <= 129,
        "clipped content must reveal the blue underlay through translucent UI, without green-page leakage",
      );
    }
  }
  if (!visible)
    assert.deepEqual(
      pixels.overPage,
      [0, 200, 0],
      "unexpected physical pixel; composition outcome is inconclusive",
    );
  let inputResult;
  if (input) {
    phase = "physical-input";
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
    let keyboardResult;
    if (!pointerOnly) {
      assert.deepEqual(await clicks(), [], "fixture starts without input");
      await physicalClick(400, 300);
      await waitFor(
        async () => (await clicks()).length === 1,
        "physical page click",
      );
      assert.deepEqual(
        await clicks(),
        [{ x: 400, y: 236 }],
        "host coordinates must map to page coordinates",
      );
      await physicalClick(100, 120);
      await waitFor(
        () => output.includes("Browser probe overlay clicked"),
        "physical overlay click reaches WarpUI",
      );
      await physicalClick(420, 320);
      await waitFor(
        async () => (await clicks()).length >= 2,
        "page remains interactive after overlay",
      );
      assert.deepEqual(
        await clicks(),
        [
          { x: 400, y: 236 },
          { x: 420, y: 256 },
        ],
        "overlay click must not reach the browser page",
      );
      assert.equal(
        output.split("Browser probe overlay clicked").length - 1,
        1,
        "overlay must handle exactly one click",
      );
      await physicalClick(900, 300);
      await waitFor(
        async () =>
          (await secondPage.evaluate(() => window.physicalClicks)).length === 1,
        "physical click routes to second native page",
      );
      assert.deepEqual(await secondPage.evaluate(() => window.physicalClicks), [
        { x: 260, y: 236 },
      ]);
      assert.equal(
        (await clicks()).length,
        2,
        "second page click must not reach first page",
      );
      await physicalClick(500, 40);
      await physicalClick(920, 320);
      await waitFor(
        async () =>
          (await secondPage.evaluate(() => window.physicalClicks)).length >= 2,
        "second page still interactive after header click",
      );
      assert.deepEqual(
        await secondPage.evaluate(() => window.physicalClicks),
        [
          { x: 260, y: 236 },
          { x: 280, y: 256 },
        ],
        "header click must not reach either page",
      );
      assert.equal((await clicks()).length, 2);
      const physicalType = (text) =>
        execute(
          "powershell.exe",
          [
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            resolve(root, "script/project-browser/type-host.ps1"),
            "-HostProcessId",
            String(child.pid),
            "-Text",
            text,
          ],
          { windowsHide: true },
        );
      const physicalKey = (key) =>
        execute(
          "powershell.exe",
          [
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            resolve(root, "script/project-browser/type-host.ps1"),
            "-HostProcessId",
            String(child.pid),
            "-Key",
            key,
          ],
          { windowsHide: true },
        );
      await physicalClick(400, 420);
      await physicalType("alpha");
      await waitFor(
        async () => (await page.locator("#typing").inputValue()) === "alpha",
        "physical keyboard reaches first page",
      );
      assert.equal(await secondPage.locator("#typing").inputValue(), "");
      const pageKeysBeforeHost = await page.evaluate(
        () => window.physicalKeys.length,
      );
      await physicalClick(500, 40);
      await physicalKey("H");
      await waitFor(
        () => output.includes("Browser probe host key received"),
        "header click returns keyboard focus to host",
      );
      assert.equal(
        await page.evaluate(() => window.physicalKeys.length),
        pageKeysBeforeHost,
        "host typing must not reach the page",
      );
      assert.equal(await page.locator("#typing").inputValue(), "alpha");
      await physicalClick(1040, 420);
      await physicalType("beta");
      await waitFor(
        async () =>
          (await secondPage.locator("#typing").inputValue()) === "beta",
        "physical keyboard follows second page focus",
      );
      assert.equal(await page.locator("#typing").inputValue(), "alpha");
      const secondKeysBeforeHost = await secondPage.evaluate(
        () => window.physicalKeys.length,
      );
      const hostKeysBeforeOverlay =
        output.split("Browser probe host key received").length - 1;
      await physicalClick(100, 120);
      await physicalKey("O");
      await waitFor(
        () =>
          output.split("Browser probe host key received").length - 1 >
          hostKeysBeforeOverlay,
        "overlay returns keyboard focus to host",
      );
      assert.equal(
        await secondPage.evaluate(() => window.physicalKeys.length),
        secondKeysBeforeHost,
      );
      assert.equal(await secondPage.locator("#typing").inputValue(), "beta");
      await physicalClick(400, 420);
      await physicalType("-ação");
      await waitFor(
        async () =>
          (await page.locator("#typing").inputValue()) === "alpha-ação",
        "Unicode input works after host focus return",
      );
      assert.equal(await secondPage.locator("#typing").inputValue(), "beta");
      const hostKeysBeforePageNavigation =
        output.split("Browser probe host key received").length - 1;
      await physicalKey("Backspace");
      await waitFor(
        async () =>
          (await page.locator("#typing").inputValue()) === "alpha-açã",
        "native Backspace edits focused browser input",
      );
      await physicalKey("Tab");
      await waitFor(
        async () =>
          (await page.evaluate(() => document.activeElement.id)) === "next",
        "native Tab moves between browser controls",
      );
      await physicalKey("Enter");
      await waitFor(
        async () => (await page.evaluate(() => window.activations)) === 1,
        "native Enter activates browser button",
      );
      assert.equal(
        output.split("Browser probe host key received").length - 1,
        hostKeysBeforePageNavigation,
        "browser keyboard navigation must not reach host",
      );
      keyboardResult = {
        status: "passed",
        firstPage: await page.locator("#typing").inputValue(),
        secondPage: await secondPage.locator("#typing").inputValue(),
        hostFocusReturnedFrom: ["header", "overlay"],
        unicodeInput: true,
        nativeKeys: ["Backspace", "Tab", "Enter"],
        buttonActivations: await page.evaluate(() => window.activations),
      };
    }
    async function pointerAction(action, x, y, delta = -120) {
      if (action === "Wheel" || action === "HorizontalWheel") {
        await pointerAction("Move", x, y);
        const first = y >= 64 && x < 640 && !(x >= 32 && x < 332 && y < 232);
        const second = y >= 64 && x >= 640;
        await waitFor(
          async () =>
            (await page.evaluate(() => window.hovering)) === first &&
            (await secondPage.evaluate(() => window.hovering)) === second,
          "pointer move is observed before wheel input",
        );
      }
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
          "-Action",
          action,
          "-WheelDelta",
          String(delta),
        ],
        { windowsHide: true },
      );
    }
    await pointerAction("Move", 500, 300);
    await waitFor(
      () => page.evaluate(() => window.hovering),
      "native mouse enters first page",
    );
    await pointerAction("Move", 900, 300);
    await waitFor(
      async () =>
        !(await page.evaluate(() => window.hovering)) &&
        (await secondPage.evaluate(() => window.hovering)),
      "native mouse leaves first page and enters second",
    );
    await pointerAction("Move", 100, 120);
    await waitFor(
      async () =>
        !(await page.evaluate(() => window.hovering)) &&
        !(await secondPage.evaluate(() => window.hovering)),
      "overlay clears hover in both pages",
    );
    await pointerAction("Wheel", 400, 300);
    await waitFor(
      () => page.evaluate(() => scrollY > 0),
      "vertical wheel scrolls first page",
    );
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
    assert.equal(
      await secondPage.evaluate(() => window.physicalWheels.length),
      0,
    );
    await pointerAction("Wheel", 100, 120);
    await pointerAction("Wheel", 500, 40);
    await pointerAction("Wheel", 900, 300);
    await waitFor(
      () => secondPage.evaluate(() => scrollY > 0),
      "wheel follows pointer to second page",
    );
    assert.equal(
      await page.evaluate(() => window.physicalWheels.length),
      1,
      "overlay/header/second page wheel must not reach first page",
    );
    assert.equal(await page.evaluate(() => scrollY), firstScroll);
    assert.equal(
      await secondPage.evaluate(() => window.physicalWheels.length),
      1,
    );
    await pointerAction("HorizontalWheel", 400, 300, 120);
    await waitFor(
      () => page.evaluate(() => scrollX > 0),
      "positive Windows horizontal wheel scrolls right",
    );
    assert.equal(await secondPage.evaluate(() => scrollX), 0);
    await pointerAction("Wheel", 400, 300, 120);
    await waitFor(
      async () => (await page.evaluate(() => scrollY)) < firstScroll,
      "reverse wheel scrolls up",
    );
    assert.equal(await page.evaluate(() => window.physicalWheels.length), 3);
    assert.equal(
      await secondPage.evaluate(() => window.physicalWheels.length),
      1,
    );
    assert.ok(
      !(
        output.includes("pointer input failed") ||
        output.includes("mouse down failed") ||
        output.includes("mouse up failed") ||
        output.includes("host focus failed")
      ),
      "native input must not report failures",
    );
    inputResult = {
      status: "passed",
      mode: pointerOnly ? "pointer-only" : "full",
      method: "Win32 SendInput",
      pageClicks: await clicks(),
      secondPageClicks: await secondPage.evaluate(() => window.physicalClicks),
      overlayClicks: output.split("Browser probe overlay clicked").length - 1,
      pointer: {
        status: "passed",
        hoverAcrossPagesAndOverlay: true,
        firstPageWheels: await page.evaluate(() => window.physicalWheels),
        secondPageWheels: await secondPage.evaluate(
          () => window.physicalWheels,
        ),
      },
      keyboard: keyboardResult,
    };
  }
  const result = {
    status: visible ? "overlay-visible" : "overlay-occluded",
    hosting: composed ? "composition" : "windowed",
    pixels,
    nativeClip,
    nativeClipViewport,
    artifacts,
    input: inputResult,
    scope: nativeClip
      ? "Native ancestor clipping with translucent UI: green content inside clip, blue underlay outside right/bottom edges, and host overlay above. No physical input is injected. Native window at 1280x800, scale 1."
      : pointerOnly
        ? "Pointer-only diagnostic: physical hover/leave and line-wheel across two pages, overlay and header. Clicks, keyboard and other input gates are not exercised. Full input gate still requires --input. Native window at 1280x800, scale 1."
        : input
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
    const diagnostics = await Promise.all(
      browser
        .contexts()
        .flatMap((context) => context.pages())
        .map(async (page) => ({
          url: page.url(),
          state: await page
            .evaluate(() => ({
              scrollX,
              scrollY,
              hovering: window.hovering,
              moves: window.physicalMoves,
              cssHover: document.documentElement.matches(":hover"),
              focused: document.hasFocus(),
              wheels: window.physicalWheels,
              clicks: window.physicalClicks,
            }))
            .catch((error) => String(error)),
        })),
    );
    await writeFile(
      resolve(artifacts, "input-diagnostics.json"),
      JSON.stringify(diagnostics, null, 2),
    );
  }
  await writeFile(
    resolve(artifacts, "result.json"),
    JSON.stringify(
      {
        ...classifyProbeFailure(phase, error),
        phase,
        nativeClip,
        mode: pointerOnly ? "pointer-only" : input ? "full" : "visual-only",
        error: String(error),
        artifacts,
      },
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
