// The JavaScript half of the binding: what is simpler, or only possible, on
// this side of the boundary. wasm-bindgen copies it next to the generated glue.

/** The message of the last Rust panic, set by the panic hook. */
let lastPanic;

export function recordPanic(message) {
  lastPanic = message;
}

export function makeError(code, message) {
  const error = new Error(message);
  error.code = code;
  return error;
}

/** Why something failed, as text: `String(error)`, as upstream prints a defect. */
export function describe(error) {
  try {
    return String(error);
  } catch {
    try {
      return Object.prototype.toString.call(error);
    } catch {
      return "[unprintable thrown value]";
    }
  }
}

/**
 * A value redacted where it is (`{"~redacted": value}`): reports print it as
 * `<redacted>`, and the runtime still compares it by its value.
 */
const REDACTED = "~redacted";
const isRedacted = (value) =>
  value !== null && typeof value === "object" && !Array.isArray(value) && Object.keys(value).length === 1 && REDACTED in value;

/** The value with every redacted part replaced by `"<redacted>"`. */
const redact = (value) => {
  if (isRedacted(value)) return "<redacted>";
  if (Array.isArray(value)) return value.map(redact);
  if (value !== null && typeof value === "object") {
    return Object.fromEntries(Object.entries(value).map(([key, field]) => [key, redact(field)]));
  }
  return value;
};

const clip = (text, max) => (text.length > max ? `${text.slice(0, max - 1)}…` : text);

/** Upstream's brief form of a value: `Tag { field: value }`, nested values elided. */
const brief = (value, depth = 0) => {
  if (isRedacted(value)) return "<redacted>";
  if (typeof value === "string") return JSON.stringify(clip(value, 24));
  if (value === null || typeof value !== "object") return String(value);
  if (Array.isArray(value)) return depth > 0 ? `[${value.length}]` : `[${value.map((v) => brief(v, 1)).join(", ")}]`;
  const tag = typeof value._tag === "string" ? value._tag : undefined;
  if (depth > 1) return tag ?? "{…}";
  const fields = Object.keys(value)
    .filter((key) => key !== "_tag")
    .map((key) => `${key}: ${brief(value[key], depth + 1)}`);
  const body = fields.length > 0 ? `{ ${fields.join(", ")} }` : tag ? "" : "{}";
  return tag && body ? `${tag} ${body}` : (tag ?? body);
};

/** A value as the runtime keeps it: its JSON (`""` for `undefined`), and its `_tag`. */
export function snapshot(value) {
  if (value === undefined) return ["", undefined];
  const json = JSON.stringify(value);
  if (json === undefined) {
    throw makeError("INVALID", `${describe(value)} is not JSON data (a function or a symbol)`);
  }
  const plain = JSON.parse(json);
  const tag = plain !== null && typeof plain === "object" && !Array.isArray(plain) && typeof plain._tag === "string" ? plain._tag : undefined;
  return [json, tag];
}

/** How a failure shows a value the runtime keeps, by its JSON: upstream's `show` (JSON, redacted). */
export function shown(json) {
  return json === "" ? "undefined" : JSON.stringify(redact(JSON.parse(json)));
}

/** How a step list shows a value the runtime keeps, by its JSON: upstream's `brief`. */
export function briefly(json) {
  return brief(revive(json));
}

/** What a view's handlers get beside the state and the event (upstream's fold context), made in one call. */
export function foldContext(key, route, source, state, envelope, at) {
  return { key, route, source, state, envelope, at };
}

/** An event's envelope as upstream's, made in one call. */
export function envelope(id, stream, seq, at, commandId, correlationId) {
  return { id, stream, seq, at, commandId, correlationId };
}

/** A fresh copy of a value the runtime keeps, for a callback to read. */
export function revive(json) {
  return json === "" ? undefined : JSON.parse(json);
}

/** Upstream's partial match: every field the expected object names matches, recursively. */
const partial = (expected, actual) => {
  if (expected !== null && typeof expected === "object" && !Array.isArray(expected)) {
    if (actual === null || typeof actual !== "object") return false;
    return Object.keys(expected).every((key) => partial(expected[key], actual[key]));
  }
  return JSON.stringify(expected) === JSON.stringify(actual);
};

export function partialMatch(expectedJson, actualJson) {
  return partial(revive(expectedJson), revive(actualJson));
}

/** Call `callback(true, value)` or `callback(false, error)` once `value` settles. */
export function watch(value, callback) {
  let promise;
  try {
    promise = Promise.resolve(value);
  } catch (error) {
    promise = Promise.reject(error);
  }
  promise.then(
    (result) => callback(true, result),
    (error) => callback(false, error),
  );
}

/**
 * Call `callback` once the host is idle: after every microtask, and after the
 * timers queued before it (a handler's own forks, say, scheduled as it ran).
 */
export function idle(callback) {
  setTimeout(callback, 0);
}

/** A promise that never settles: the answer to an effect of a task that is gone. */
export function never() {
  return new Promise(() => {});
}

const asError = (error) => {
  if (error instanceof WebAssembly.RuntimeError && lastPanic !== undefined) {
    return makeError("PANIC", `alchemy-domain-test-wasm panicked: ${lastPanic}`);
  }
  return error;
};

/**
 * Drive a future of the module (a story's run, a host's settle, a wait for a
 * saga run's result) to its end: poll it whenever it is woken, until it
 * settles. `poll` answers `undefined` while it goes on and `{ value }` once
 * it ends. A Rust panic traps out of `poll`; it rejects the promise with the
 * panic's message instead of leaving it pending.
 */
export function drive(run) {
  return new Promise((resolve, reject) => {
    let queued = false;
    let over = false;
    const finish = () => {
      over = true;
      try {
        run.free();
      } catch {
        // A run that trapped may not free.
      }
    };
    const step = () => {
      queued = false;
      if (over) return;
      let outcome;
      try {
        outcome = run.poll(wake);
      } catch (error) {
        finish();
        reject(asError(error));
        return;
      }
      if (outcome !== undefined) {
        finish();
        resolve(outcome.value);
      }
    };
    const wake = () => {
      if (!queued && !over) {
        queued = true;
        queueMicrotask(step);
      }
    };
    step();
  });
}
