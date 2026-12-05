/// Who sends a command: what a session middleware would provide.
#[derive(Clone, Debug, PartialEq)]
pub enum CurrentActor {
    Customer(String),
    System,
}
