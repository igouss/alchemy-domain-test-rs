// What every topic of the smoke test shares: `check` runs one check and keeps its result, and
// `summary` says how many passed.

const results = [];

export const check = async (name, body) => {
  try {
    await body();
    results.push(["ok", name]);
    console.log(`ok   ${name}`);
  } catch (error) {
    results.push(["FAIL", name]);
    console.log(`FAIL ${name}\n${error?.stack ?? error}`);
  }
};

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Print how many checks passed: the process's exit code, 0 when all did. */
export const summary = () => {
  const failed = results.filter(([status]) => status !== "ok");
  console.log(`\n${results.length - failed.length} passed, ${failed.length} failed`);
  return failed.length === 0 ? 0 : 1;
};
