export function classifyProbeFailure(phase, error) {
  const firstLine =
    typeof error?.stderr === "string" ? error.stderr.split(/\r?\n/, 1)[0] : "";
  const foregroundUnavailable = [
    "Probe is not foreground; refusing physical input",
    "Foreground changed; refusing physical input",
    "Probe is not foreground; refusing keyboard input",
  ].includes(firstLine);
  return {
    status:
      phase === "physical-input" && !foregroundUnavailable
        ? "input-check-failed"
        : "inconclusive",
    ...(foregroundUnavailable ? { reason: "foreground-unavailable" } : {}),
  };
}
