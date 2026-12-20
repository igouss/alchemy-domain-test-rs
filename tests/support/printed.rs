//! The stories a failure prints, each as a story's `Display` writes it: a printed story, pasted,
//! writes itself back as it printed, and fails on the rule it ends holding.

use alchemy_domain_test::story::{StepKind, StoryFailure};

/// Each story `message` prints under an "as a story:" line, in order: its lines, as far in as
/// its `Story::new()` and no further out, with that indentation taken off.
pub(crate) fn printed_stories(message: &str) -> Vec<String> {
    let mut lines = message.lines();
    let mut stories = Vec::new();
    while lines.by_ref().any(|line| line.ends_with("as a story:")) {
        let mut story = lines.clone().peekable();
        let Some(head) = story.peek() else { break };
        let indent = head.len() - head.trim_start().len();
        let within = |line: &&str| !line.trim().is_empty() && line[..indent].trim().is_empty();
        let written = story.take_while(|line| line.len() > indent && within(line));
        stories.push(written.map(|line| &line[indent..]).collect::<Vec<_>>().join("\n"));
    }
    stories
}

/// Where a story failed: the failed step's number, its kind, and what it names.
pub(crate) fn failed_at(failure: &StoryFailure) -> (usize, StepKind, &str) {
    let step = failure.step().expect("failed at a step");
    let failed = &failure.steps()[step - 1];
    (failed.step, failed.kind, &failed.summary)
}
