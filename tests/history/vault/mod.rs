//! The vault (upstream's Vault.test.ts and Address.test.ts): a command's plain values are sealed,
//! a plain value made anywhere else is never stored, and shredding a key leaves copies unreadable.

mod addresses;
mod customers;
mod notebooks;
mod sealing;
mod server_code;
