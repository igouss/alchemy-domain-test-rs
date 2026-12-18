Up: [README.md](../README.md)

## Decisions

A `Decision` decides one command atomically across several aggregate instances: it reads every instance the command
names, decides against their states together, and records events on them — all commit or none do. It holds no
state of its own; each instance folds its events through its own `evolve`, so views, projections, policies, and
aggregate rules see them normally. Use a decision when a rule spans instances (e.g. a transfer between two
accounts) and a saga would expose an intermediate state. <!-- test: tests/verification/decisions/deciding.rs::a_decisions_command_records_on_each_instance_replies_and_rejects --> <!-- test: tests/verification/enforced_invariants/hosts.rs::a_decision_that_would_break_one_commits_on_no_instance -->

A decision's `transitions()` check rules across the instances together. A story does not enforce them; `Verify`
checks them on every step that records an event, and single-step verifiers (`check_decision_step`,
`proptest::check_decision`, `bolero::check_decision`, `kani::prove_decision`) check them inductively. <!-- test: tests/verification/decisions/verifying.rs::a_step_that_breaks_a_decisions_rule_is_found_with_its_story --> <!-- test: tests/verification/decisions/verifying.rs::a_story_holds_no_step_to_a_decisions_rule -->

See `alchemy_domain_test::decision` rustdoc for trait signatures and runnable examples.
