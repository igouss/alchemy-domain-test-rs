Up: [What is not ported](what-is-not-ported.md)

## Rust idioms

What the port does the way Rust does it, or where it differs on purpose.

- **Rust types are the schema**: a state, a row or an event is a Rust type or a JSON value, never a Schema, so
  upstream's checks of schemas and JSON forms have nothing to check (`InvalidInitial`, `InitialNotJson`,
  `NoJsonForm`, `PagedWithoutSuccess`, `MissingInitial`; a view without `initial` keeps no state), nor has
  decoding by tag (`DuplicateEventTag`, `UnknownEvent`: a value carries its type). Of external systems, the
  schema checks of a call (`ExternalSystemSchemaError`, undeclared fields dropped, `validate: false`): a typed
  operation's input, output and error are Rust types, so an adapter cannot answer what its operation does not
  declare.
- **Keys**: keys are strings, so there are no key schemas (`MissingKeyOf`, `WriterKeyMismatch`), and no key
  type a stream's writers must share.
- **Names a JavaScript class reserves** (`ReservedMember`, `ReservedOperation`) are not reserved, and a block is
  named by its type's `NAME`.
- **Declarations are values.** Of declarations, annotations (`Domain.Annotations`: a declaration's description, the keys an app
  adds) and reading a model's declarations back as values (`Model.commands`, a decision's `reads`): a Rust
  declaration's documentation is its doc comment, and its parts are its types. A rejection's `httpApiStatus` is
  an Api's. Declarations given as thunks (a model or a block whose props are functions, for modules that
  import each other): a Rust model is built once, from values, and Rust modules that use each other compile.
- **The command's target names its instance**: a `Cx` carries the command id, the version and the time, and
  no stream (the command's target names its instance).
- **Time**: a typed story's `advance` takes a `Duration`; a dynamic one keeps upstream's texts. A host has one
  clock.
- **Numbers**: an `Int` overflow or a division by zero dies with its own message, and a JavaScript number past
  ±(2^53−1) is refused at the wasm boundary.
- **A host is single-threaded**, as the runtime is: work at once is futures awaited together
  (`effects::all`), and decisions sent at once commit one at a time. <!-- test: tests/platform/host/racing.rs::transfers_sent_at_once_never_overdraw -->
- **Request contexts are checked as a step runs**: the compile error of a step sent without the context its
  command, query or read declares (test/types/Story.ts: `@ts-expect-error Reset needs Story.provide(Test/Operator)
  before it`) is, here, `Reset needs the request context Operator, and was sent without it` (asked, read). <!-- test: tests/stories/story/services.rs::a_command_sent_without_its_context_dies_naming_it --> Typing it takes a type-level list of what a story has provided, and stable Rust cannot tell two types
  apart in a trait: a story that provides one type twice (the bank's customer, then its agent, both
  `CurrentActor`) leaves the list holding it twice, where finding it is ambiguous (E0283), and replacing it as it
  is provided again takes the same inequality. A step group that provides
  (`fn deposits() -> Story<WhiteBox, After<DepositMoney>>`) would also name the list in its type. A host's
  `Caller` is in the same place: it provides a type over the host's own.
- **The search runs the code.** Upstream's reader of TypeScript source (the prover's interpreter of `decide`,
  `evolve` and rules, its models of the library functions it reads, the files it loads, and the conformance
  tables, page and skill that quote it): the port's prover reads Rust (`alchemy-domain-prove`), and its search
  runs the code. So `allow.skipped`, with which upstream's explorer leaves out a policy it cannot follow until it
  is allowed by name, has nothing to allow: the port's search runs every policy, so none is left out. Disagreements
  between the explorer and the code ("a model that does not do what the explorer read is not verified"), which
  upstream checks its reader against, cannot arise: what the prover does not follow is `NotTranslated` at
  the line, <!-- test: prove/tests/rules/not_followed.rs::what_cannot_be_followed_is_reported --> and the schema fit is proved (`Proof::fits`). Upstream's `Verify` replays a found history through
  the story steps `Probe` (it reads the model mid-story) and `Loose` (a later command may be rejected with no
  step saying so); the port's `Verify` checks its runs itself and replays nothing through a story.
- **Reports**: a defect prints as its message (`died with boom`), where JavaScript prints `Error: boom` (the
  binding's dialect prints upstream's); a story step that records an undeclared event or an unsealed value fails
  at that step, where upstream's story dies with no report; a run that died counts `defect` in `domain.runs`,
  where upstream's reads only a failure's tag and counts `ok`. <!-- test: tests/platform/telemetry/defects.rs::a_run_that_dies_ends_as_a_defect_and_counts_it --> No exporter: a `Tracer` and a `Meter`
  are where an OpenTelemetry SDK plugs in.
