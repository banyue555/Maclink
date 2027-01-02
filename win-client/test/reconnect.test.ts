import assert from "node:assert/strict";
import test from "node:test";
import {
  REPAIR_REQUIRED_CODE,
  codeForAttempt,
  decidePairing,
} from "../src/reconnect.ts";

const host = "host-1";

test("valid session_token resumes on reconnect without a pairing code", () => {
  assert.deepEqual(
    decidePairing({ reconnecting: true, hostPaired: true, savedHostId: host, hostId: host, hasCode: false }),
    { kind: "resume" },
  );
  // Even if a code was typed earlier, an accepted token still resumes.
  assert.deepEqual(
    decidePairing({ reconnecting: true, hostPaired: true, savedHostId: host, hostId: host, hasCode: true }),
    { kind: "resume" },
  );
});

test("reconnect never replays the remembered pairing code", () => {
  assert.equal(codeForAttempt(true, "042681"), null);
  assert.equal(codeForAttempt(false, "042681"), "042681");
  const decision = decidePairing({
    reconnecting: true, hostPaired: false, savedHostId: host, hostId: host, hasCode: true,
  });
  assert.equal(decision.kind, "repair_required");
});

test("Host restart or rejected token on reconnect requires re-pairing and clears the stale token", () => {
  const decision = decidePairing({
    reconnecting: true, hostPaired: false, savedHostId: host, hostId: host, hasCode: true,
  });
  assert.equal(decision.kind, "repair_required");
  if (decision.kind === "repair_required") {
    assert.equal(decision.clearSaved, true);
    assert.match(decision.message, /pairing code/i);
    assert.match(decision.message, /restarted/);
  }
  assert.equal(REPAIR_REQUIRED_CODE, "repair_required");
});

test("paired hello for a different host_id is not treated as a valid session", () => {
  const decision = decidePairing({
    reconnecting: true, hostPaired: true, savedHostId: "other-host", hostId: host, hasCode: false,
  });
  assert.equal(decision.kind, "repair_required");
});

test("initial connect still pairs with the code the user typed", () => {
  assert.deepEqual(
    decidePairing({ reconnecting: false, hostPaired: false, savedHostId: null, hostId: host, hasCode: true }),
    { kind: "pair" },
  );
  // After a restart, a manual reconnect with the new code is allowed to pair.
  assert.deepEqual(
    decidePairing({ reconnecting: false, hostPaired: false, savedHostId: host, hostId: host, hasCode: true }),
    { kind: "pair" },
  );
  const missing = decidePairing({
    reconnecting: false, hostPaired: false, savedHostId: host, hostId: host, hasCode: false,
  });
  assert.equal(missing.kind, "repair_required");
});
