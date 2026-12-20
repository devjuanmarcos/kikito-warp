import assert from "node:assert/strict";
import test from "node:test";

import { classifyProbeFailure } from "./diagnostics.mjs";

for (const message of [
  "Probe is not foreground; refusing physical input",
  "Foreground changed; refusing physical input",
  "Probe is not foreground; refusing keyboard input",
]) {
  test(`foreground guard remains inconclusive: ${message}`, () => {
    const error = Object.assign(new Error("helper failed"), {
      stderr: `${message}\r\nPowerShell location details`,
    });
    assert.deepEqual(classifyProbeFailure("physical-input", error), {
      status: "inconclusive",
      reason: "foreground-unavailable",
    });
  });
}

test("a functional assertion remains an input failure", () => {
  assert.deepEqual(
    classifyProbeFailure(
      "physical-input",
      new Error("pointer did not reenter"),
    ),
    { status: "input-check-failed" },
  );
});

test("a helper failure is not ignored merely because its text mentions foreground", () => {
  assert.deepEqual(
    classifyProbeFailure("physical-input", {
      stderr:
        "SendInput failed\nProbe is not foreground; refusing physical input",
    }),
    { status: "input-check-failed" },
  );
});

test("startup and capture failures cannot approve the input gate", () => {
  for (const phase of ["startup", "capture"]) {
    assert.deepEqual(
      classifyProbeFailure(phase, new Error("capture unavailable")),
      {
        status: "inconclusive",
      },
    );
  }
});
