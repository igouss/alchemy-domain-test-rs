/**
 * Local stand-in for `@alchemy.run/test` under vitest.
 *
 * The published `@alchemy.run/test` (2.0.0-beta.88) registers tests into its own
 * registry, which only its Bun runner (`alchemy-test`) executes; under vitest it
 * would collect nothing. This module keeps its surface and semantics
 * (packages/alchemy-test/src/Api.ts upstream) and registers with vitest instead:
 *
 * - `expect`, `assert`, `equals`, `stringify`, `AssertionError` are the real ones,
 *   re-exported from the npm package (`@alchemy.run/test/Expect`, dependency-free).
 * - `it.effect`: scoped, with TestClock + TestConsole (upstream's `TestEnv`); it is
 *   `@effect/vitest`'s `it.effect`, which upstream documents it matches.
 * - `it.live`: scoped only (`@effect/vitest`'s `it.live`).
 * - plain `it`: a body that returns an Effect fails, as upstream's `fromFn` does.
 * - options `{ timeout }` pass through; `tags` and `exclusive` only affect upstream's
 *   runner selection/scheduling and are dropped; `optInTags` makes the test or suite
 *   skipped, because upstream's runner skips it unless a --tags filter names it.
 * - `retry` is NOT applied (upstream's CLI default is 2 retries): a conformance run
 *   must not hide flaky outcomes.
 */
import { it as effectIt } from "@effect/vitest";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import * as Layer from "effect/Layer";
import * as Scope from "effect/Scope";
import * as TestClock from "effect/testing/TestClock";
import * as TestConsole from "effect/testing/TestConsole";
import * as V from "vitest";

export {
  assert,
  AssertionError,
  equals,
  expect,
  stringify,
  type Assert,
  type Expect,
  type Matchers,
} from "@alchemy.run/test/Expect";

type Tags = string | ReadonlyArray<string>;

export type TestOptions =
  | number
  | {
      readonly tags?: Tags;
      readonly optInTags?: Tags;
      readonly timeout?: number;
      readonly retry?: number;
      readonly repeats?: number;
      readonly exclusive?: unknown;
    };

export interface DescribeOptions {
  readonly tags?: Tags;
  readonly optInTags?: Tags;
  readonly concurrent?: boolean;
  readonly sequential?: boolean;
  readonly timeout?: number;
}

export interface TestContext {
  readonly signal?: AbortSignal;
}

const timeoutOf = (options?: TestOptions): number | undefined =>
  typeof options === "number" ? options : options?.timeout;

const hasOptIn = (options?: { readonly optInTags?: Tags } | number): boolean => {
  if (typeof options !== "object" || options === null) return false;
  const t = options.optInTags;
  return t !== undefined && (typeof t === "string" ? t.length > 0 : t.length > 0);
};

// ---------------------------------------------------------------------------
// describe
// ---------------------------------------------------------------------------

type Mode = "run" | "skip" | "only" | "todo";
interface DescribeConfig {
  readonly mode: Mode;
  readonly sequential: boolean;
}

export interface DescribeFn {
  (
    name: string | (() => void),
    body?: (() => void) | DescribeOptions | number,
    bodyOrTimeout?: (() => void) | number,
  ): void;
  readonly sequential: DescribeFn;
  readonly concurrent: DescribeFn;
  readonly skip: DescribeFn;
  readonly only: DescribeFn;
  readonly todo: DescribeFn;
  skipIf(condition: unknown): DescribeFn;
  runIf(condition: unknown): DescribeFn;
  each<T>(cases: ReadonlyArray<T>): (name: string, fn: (args: T) => void, options?: TestOptions) => void;
}

const vitestDescribe = (mode: Mode) =>
  mode === "skip" ? V.describe.skip : mode === "only" ? V.describe.only : mode === "todo" ? V.describe.todo : V.describe;

const makeDescribe = (config: DescribeConfig): DescribeFn => {
  const fn = (
    nameOrBody: string | (() => void),
    second?: (() => void) | DescribeOptions | number,
    third?: (() => void) | number,
  ): void => {
    let name: string;
    let body: (() => void) | undefined;
    let sequential = config.sequential;
    let mode = config.mode;
    let timeout: number | undefined;
    if (typeof nameOrBody === "function") {
      name = "";
      body = nameOrBody;
    } else {
      name = nameOrBody;
      if (typeof second === "function") {
        body = second;
        if (typeof third === "number") timeout = third;
      } else if (typeof second === "object" && second !== null) {
        if (hasOptIn(second) && mode === "run") mode = "skip";
        if (second.concurrent === true || second.sequential === false) sequential = false;
        else if (second.concurrent === false || second.sequential === true) sequential = true;
        timeout = second.timeout;
        body = typeof third === "function" ? third : undefined;
      } else {
        if (typeof second === "number") timeout = second;
        body = typeof third === "function" ? third : undefined;
      }
    }
    const d = vitestDescribe(mode);
    const opts = { sequential, concurrent: !sequential, ...(timeout === undefined ? {} : { timeout }) };
    if (mode === "todo") {
      V.describe.todo(name);
      return;
    }
    d(name, opts, body ?? (() => {}));
  };
  const withMethods = Object.assign(fn, {
    each:
      <T>(cases: ReadonlyArray<T>) =>
      (name: string, eachBody: (args: T) => void, options?: TestOptions) => {
        cases.forEach((args, index) => {
          fn(
            formatEachName(name, args, index),
            typeof options === "object" ? { tags: options.tags, optInTags: options.optInTags } : {},
            () => eachBody(args),
          );
        });
      },
    skipIf: (condition: unknown) => makeDescribe(condition ? { ...config, mode: "skip" } : config),
    runIf: (condition: unknown) => makeDescribe(condition ? config : { ...config, mode: "skip" }),
  });
  Object.defineProperties(withMethods, {
    sequential: { get: () => makeDescribe({ ...config, sequential: true }) },
    concurrent: { get: () => makeDescribe({ ...config, sequential: false }) },
    skip: { get: () => makeDescribe({ ...config, mode: "skip" }) },
    only: { get: () => makeDescribe({ ...config, mode: "only" }) },
    todo: { get: () => makeDescribe({ ...config, mode: "todo" }) },
  });
  return withMethods as DescribeFn;
};

export const describe: DescribeFn = makeDescribe({ mode: "run", sequential: true });

// ---------------------------------------------------------------------------
// it.effect / it.live
// ---------------------------------------------------------------------------

export type EffectTestFunction<R> = (ctx: TestContext) => Effect.Effect<unknown, unknown, R>;

export interface Tester<R> {
  (name: string, self: EffectTestFunction<R>, options?: TestOptions): void;
  skip(name: string, self: EffectTestFunction<R>, options?: TestOptions): void;
  skipIf(condition: unknown): (name: string, self: EffectTestFunction<R>, options?: TestOptions) => void;
  runIf(condition: unknown): (name: string, self: EffectTestFunction<R>, options?: TestOptions) => void;
  only(name: string, self: EffectTestFunction<R>, options?: TestOptions): void;
  fails(name: string, self: EffectTestFunction<R>, options?: TestOptions): void;
  each<T>(
    cases: ReadonlyArray<T>,
  ): (name: string, self: (args: T) => Effect.Effect<unknown, unknown, R>, options?: TestOptions) => void;
}

// biome-ignore lint: the @effect/vitest tester types are wide
type EffectTester = any;

const makeTester = <R>(base: EffectTester): Tester<R> => {
  const register = (
    name: string,
    self: EffectTestFunction<R>,
    options: TestOptions | undefined,
    mode: "run" | "skip" | "only" | "fails",
  ) => {
    const m = mode === "run" && hasOptIn(options) ? "skip" : mode;
    const body = () => Effect.suspend(() => self({}));
    const timeout = timeoutOf(options);
    if (m === "skip") base.skip(name, body, timeout);
    else if (m === "only") base.only(name, body, timeout);
    else if (m === "fails") base.fails(name, body, timeout);
    else base(name, body, timeout);
  };
  const fn = ((name, self, options) => register(name, self, options, "run")) as Tester<R>;
  return Object.assign(fn, {
    skip: (name: string, self: EffectTestFunction<R>, options?: TestOptions) => register(name, self, options, "skip"),
    skipIf: (condition: unknown) => (name: string, self: EffectTestFunction<R>, options?: TestOptions) =>
      register(name, self, options, condition ? "skip" : "run"),
    runIf: (condition: unknown) => (name: string, self: EffectTestFunction<R>, options?: TestOptions) =>
      register(name, self, options, condition ? "run" : "skip"),
    only: (name: string, self: EffectTestFunction<R>, options?: TestOptions) => register(name, self, options, "only"),
    fails: (name: string, self: EffectTestFunction<R>, options?: TestOptions) => register(name, self, options, "fails"),
    each:
      <T>(cases: ReadonlyArray<T>) =>
      (name: string, self: (args: T) => Effect.Effect<unknown, unknown, R>, options?: TestOptions) => {
        cases.forEach((args, index) => {
          register(formatEachName(name, args, index), () => self(args), options, "run");
        });
      },
  });
};

const formatEachName = (name: string, args: unknown, index: number): string => {
  let out = name;
  if (out.includes("$") && typeof args === "object" && args !== null) {
    out = out.replace(/\$([a-zA-Z_$][\w.$]*)/g, (match, path: string) => {
      const value = path
        .split(".")
        .reduce<unknown>(
          (acc, key) => (acc !== null && typeof acc === "object" ? (acc as Record<string, unknown>)[key] : undefined),
          args,
        );
      return value === undefined ? match : String(value);
    });
  }
  if (out.includes("%")) {
    out = out.replace(/%[sdifjo#]/g, () => (typeof args === "object" ? JSON.stringify(args) : String(args)));
  }
  return out === name ? `${name} [${index}]` : out;
};

// ---------------------------------------------------------------------------
// it / test
// ---------------------------------------------------------------------------

const RETURNED_EFFECT =
  "The test body returned an Effect, which a plain `it`/`test` never runs. Use `it.effect` (or `test.effect`).";

const fromFn = (fn: (ctx: TestContext) => unknown) => async () => {
  const result = await fn({});
  if (Effect.isEffect(result)) throw new Error(`ReturnedEffectError: ${RETURNED_EFFECT}`);
};

export interface TestFn {
  (name: string, fn?: (ctx: TestContext) => unknown, options?: TestOptions): void;
  skip(name: string, fn?: (ctx: TestContext) => unknown, options?: TestOptions): void;
  only(name: string, fn?: (ctx: TestContext) => unknown, options?: TestOptions): void;
  todo(name: string, fn?: (ctx: TestContext) => unknown, options?: TestOptions): void;
  fails(name: string, fn?: (ctx: TestContext) => unknown, options?: TestOptions): void;
  skipIf(condition: unknown): (name: string, fn?: (ctx: TestContext) => unknown, options?: TestOptions) => void;
  runIf(condition: unknown): (name: string, fn?: (ctx: TestContext) => unknown, options?: TestOptions) => void;
  each<T>(cases: ReadonlyArray<T>): (name: string, fn: (args: T) => unknown, options?: TestOptions) => void;
  readonly effect: Tester<Scope.Scope | TestClock.TestClock | TestConsole.TestConsole>;
  readonly live: Tester<Scope.Scope>;
}

const registerFnTest = (
  name: string,
  fn: ((ctx: TestContext) => unknown) | undefined,
  options: TestOptions | undefined,
  mode: Mode | "fails",
): void => {
  if (fn === undefined || mode === "todo") {
    V.it.todo(name);
    return;
  }
  const m = mode === "run" && hasOptIn(options) ? "skip" : mode;
  const timeout = timeoutOf(options);
  const body = fromFn(fn);
  if (m === "skip") V.it.skip(name, body, timeout);
  else if (m === "only") V.it.only(name, body, timeout);
  else if (m === "fails") V.it.fails(name, body, timeout);
  else V.it(name, body, timeout);
};

const makeTestFn = (): TestFn => {
  const fn = ((name, body, options) => registerFnTest(name, body, options, "run")) as TestFn;
  return Object.assign(fn, {
    skip: (name: string, body?: (ctx: TestContext) => unknown, options?: TestOptions) =>
      registerFnTest(name, body, options, "skip"),
    only: (name: string, body?: (ctx: TestContext) => unknown, options?: TestOptions) =>
      registerFnTest(name, body, options, "only"),
    todo: (name: string, body?: (ctx: TestContext) => unknown, options?: TestOptions) =>
      registerFnTest(name, body, options, "todo"),
    fails: (name: string, body?: (ctx: TestContext) => unknown, options?: TestOptions) =>
      registerFnTest(name, body, options, "fails"),
    skipIf: (condition: unknown) => (name: string, body?: (ctx: TestContext) => unknown, options?: TestOptions) =>
      registerFnTest(name, body, options, condition ? "skip" : "run"),
    runIf: (condition: unknown) => (name: string, body?: (ctx: TestContext) => unknown, options?: TestOptions) =>
      registerFnTest(name, body, options, condition ? "run" : "skip"),
    each:
      <T>(cases: ReadonlyArray<T>) =>
      (name: string, body: (args: T) => unknown, options?: TestOptions) => {
        cases.forEach((args, index) => {
          registerFnTest(formatEachName(name, args, index), () => body(args), options, "run");
        });
      },
    effect: makeTester<Scope.Scope | TestClock.TestClock | TestConsole.TestConsole>(effectIt.effect),
    live: makeTester<Scope.Scope>(effectIt.live),
  });
};

export const it: TestFn = makeTestFn();
export const test: TestFn = it;

// ---------------------------------------------------------------------------
// Hooks (plain functions, as upstream's index exports them)
// ---------------------------------------------------------------------------

export const beforeAll = (fn: () => unknown, timeout?: number): void => V.beforeAll(async () => void (await fn()), timeout);
export const afterAll = (fn: () => unknown, timeout?: number): void => V.afterAll(async () => void (await fn()), timeout);
export const beforeEach = (fn: () => unknown, timeout?: number): void =>
  V.beforeEach(async () => void (await fn()), timeout);
export const afterEach = (fn: () => unknown, timeout?: number): void => V.afterEach(async () => void (await fn()), timeout);

// ---------------------------------------------------------------------------
// layer: share a Layer across the tests of a block (upstream Api.ts `layer`)
// ---------------------------------------------------------------------------

const TestEnv = Layer.mergeAll(TestConsole.layer, TestClock.layer());

export interface LayerMethods<R> {
  effect: Tester<R | Scope.Scope | TestClock.TestClock | TestConsole.TestConsole>;
  layer<R2, E2>(
    nested: Layer.Layer<R2, E2, R>,
    options?: { readonly timeout?: number },
  ): {
    (f: (it: LayerMethods<R | R2>) => void): void;
    (name: string, f: (it: LayerMethods<R | R2>) => void): void;
  };
}

export const layer =
  <R, E>(
    layer_: Layer.Layer<R, E>,
    options?: { readonly memoMap?: Layer.MemoMap; readonly timeout?: number; readonly excludeTestServices?: boolean },
  ) =>
  (...args: [name: string, f: (it: LayerMethods<R>) => void] | [f: (it: LayerMethods<R>) => void]): void => {
    const excludeTestServices = options?.excludeTestServices ?? false;
    const withTestEnv = excludeTestServices ? layer_ : Layer.provideMerge(layer_, TestEnv);
    const memoMap = options?.memoMap ?? Effect.runSync(Layer.makeMemoMap);
    const scope = Scope.makeUnsafe();
    const contextEffect = Layer.buildWithMemoMap(withTestEnv as Layer.Layer<R, E>, memoMap, scope).pipe(
      Effect.orDie,
      Effect.cached,
      Effect.runSync,
    );
    const methods = (): LayerMethods<R> => ({
      effect: makeTester<R | Scope.Scope | TestClock.TestClock | TestConsole.TestConsole>(
        Object.assign(
          (name: string, self: () => Effect.Effect<unknown, unknown, never>, timeout?: number) =>
            effectIt.live(
              name,
              () => Effect.flatMap(contextEffect, (context) => self().pipe(Effect.scoped, Effect.provide(context))),
              timeout,
            ),
          {
            skip: (name: string, _self: unknown, timeout?: number) => V.it.skip(name, () => {}, timeout),
            only: (name: string, self: () => Effect.Effect<unknown, unknown, never>, timeout?: number) =>
              effectIt.live.only(
                name,
                () => Effect.flatMap(contextEffect, (context) => self().pipe(Effect.scoped, Effect.provide(context))),
                timeout,
              ),
            fails: (name: string, self: () => Effect.Effect<unknown, unknown, never>, timeout?: number) =>
              effectIt.live.fails(
                name,
                () => Effect.flatMap(contextEffect, (context) => self().pipe(Effect.scoped, Effect.provide(context))),
                timeout,
              ),
          },
        ),
      ),
      layer: ((nested: Layer.Layer<any, any, any>, nestedOptions?: { readonly timeout?: number }) =>
        layer(Layer.provideMerge(nested, withTestEnv as Layer.Layer<any, any>), {
          ...nestedOptions,
          memoMap: Layer.forkMemoMapUnsafe(memoMap),
          excludeTestServices,
        })) as any,
    });
    const register = (): void => {
      V.afterAll(() => Effect.runPromise(Scope.close(scope, Exit.void)), options?.timeout);
      const f = (args.length === 1 ? args[0] : args[1]) as (it: LayerMethods<R>) => void;
      f(methods());
    };
    if (args.length === 2) describe(args[0], register);
    else register();
  };
