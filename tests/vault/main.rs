//! The vault: upstream's Vault.test.ts and Address.test.ts. A command's
//! plain value is sealed as it arrives, wherever it is in the command; an
//! event that holds one made any other way is never stored (upstream's
//! `Unsealed`); a query opens it where it is served; shredding the
//! subject's key leaves every copy unreadable and changes no stored event.

mod addresses;
mod customers;
mod notebooks;
mod sealing;
mod server_code;
