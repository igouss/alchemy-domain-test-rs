Up: [conformance/README.md](../README.md)

## Test files and the shim

`shim/Story.ts` exports what the tests import from `@alchemy.run/domain/Story`: `Story`
(upstream's step constructors with `make` replaced) and upstream's types and `StoryFailure`
(`export *`). Some test files destructure the steps (`const { given, when, then } = Story`).
